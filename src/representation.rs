//! Native values have a single structural representation. Call contracts
//! and code generation must agree even for different source-level types.
mod constructors;
use crate::{
    ast::{Data, Error, Result},
    solve::Subst,
    types::Ty,
    world::World,
};
pub(crate) use constructors::Constructors;
use std::collections::{BTreeMap, BTreeSet};

/// Layout decisions are per compilation. Semantic analysis and the
/// reference backend use the logical view. Native emission supplies a
/// read-only snapshot of the current quantified storage requirements.
pub(crate) struct LayoutContext<'a> {
    world: &'a World,
    pub(crate) field_layouts: Option<&'a crate::ir::Indirect>,
}
impl World {
    pub(crate) fn layouts(&self) -> LayoutContext<'_> {
        LayoutContext {
            world: self,
            field_layouts: None,
        }
    }
}
impl<'a> LayoutContext<'a> {
    pub(crate) fn with_fields(mut self, fields: &'a crate::ir::Indirect) -> Self {
        self.field_layouts = Some(fields);
        self
    }
}
impl std::ops::Deref for LayoutContext<'_> {
    type Target = World;
    fn deref(&self) -> &World {
        self.world
    }
}

fn unsupported(at: usize, reason: impl std::fmt::Display) -> Error {
    Error::new("E620", at, format!("native layout: {reason}"))
}
pub(crate) fn record<'a>(w: &'a World, t: &Ty) -> Option<&'a [Ty]> {
    w.data
        .get(t.root())
        .filter(|d| d.head.has("repr"))
        .map(|d| d.variants[0].1.as_slice())
}

type Entries = BTreeMap<Ty, Vec<Ty>>;

/// Keep nominal identity, including recursion, without expanding recursive
/// definitions while translating a signature. A private final argument carries
/// the logical substitutions needed for arrows declared *inside* a variant.
pub(crate) fn physical(w: &LayoutContext<'_>, ty: &Ty, entries: &Entries) -> Ty {
    let open = w
        .field_layouts
        .is_some_and(crate::ir::Indirect::has_open_schemes);
    ty.transform(&mut |t| match t {
        Ty::Var(_) => Some(Ty::name("#empty")),
        Ty::Tuple(fields)
            if w.field_layouts.is_some() && fields.iter().any(|x| matches!(x, Ty::Forall(..))) =>
        {
            let rank = w.field_layouts.as_ref().unwrap();
            Some(Ty::Tuple(
                fields
                    .iter()
                    .map(|field| {
                        if matches!(field, Ty::Forall(..)) {
                            Ty::adapter_table(rank.slots(field).to_vec())
                        } else {
                            physical(w, field, entries)
                        }
                    })
                    .collect(),
            ))
        }
        Ty::Fn(..) => Some(
            entries
                .get(t)
                .cloned()
                .map(Ty::adapter_table)
                .unwrap_or_else(|| t.clone()),
        ),
        Ty::App(..) if (open || !entries.is_empty()) && w.data.contains_key(t.root()) => {
            let vars = t.vars();
            if vars.is_empty() {
                return Some(t.clone());
            }
            let fields = stored_arrows(w, t, entries, &vars);
            let args = t.parts().1.into_iter().map(|arg| physical(w, arg, entries));
            let repr = Ty::applied(t.root(), args);
            // A quantified field may refer to a parameter of its owner.
            // Retain the logical parameter even when no unquantified
            // arrows occur, so a field lookup never sees #empty in its place.
            let quantified = open
                && InstanceShape::analyze(&w.layouts(), t, t, 0)
                    .is_ok_and(|shape| shape.deferred || !shape.schemes.is_empty());
            Some(if fields.is_empty() && !quantified {
                repr
            } else {
                repr.app(seal_fields(t, fields))
            })
        }
        _ => None,
    })
}

/// Sharing a parameter with a closure does not imply storing it. Include
/// only the arrows reachable through the nominal declaration. If expansion
/// exceeds the type budget, retain all candidates until the checked layout
/// walk can report the error at the actual use site.
fn stored_arrows<'a>(
    w: &LayoutContext<'_>,
    t: &Ty,
    entries: &'a Entries,
    vars: &BTreeSet<Ty>,
) -> Vec<(&'a Ty, &'a Vec<Ty>)> {
    let non_arrow = t
        .transform(&mut |p| matches!(p, Ty::Fn(..)).then(Ty::unit))
        .vars();
    let mut candidates = entries
        .iter()
        .filter(|(f, _)| {
            let params = f.vars();
            params.is_subset(vars) && !params.is_disjoint(&non_arrow)
        })
        .collect::<Vec<_>>();
    if !candidates.is_empty()
        && let Ok(shape) = InstanceShape::analyze(w, t, t, 0)
        && !shape.deferred
    {
        candidates.retain(|(f, _)| shape.arrows.iter().any(|(a, _)| a == *f));
    }
    candidates
}

/// Number the local layout parameters in order of appearance. Two
/// consumers with independently inferred variables can then agree on the
/// same closed table. Slots are already physical and must stay opaque.
fn seal_fields(t: &Ty, fields: Vec<(&Ty, &Vec<Ty>)>) -> Ty {
    let mut binders = Subst::new();
    let mut names = Vec::new();
    let original = t.transform(&mut |part| {
        if !matches!(part, Ty::Var(_)) {
            return None;
        }
        let next = binders.len();
        Some(
            binders
                .entry(part.clone())
                .or_insert_with(|| {
                    let name = Ty::name(format!("#layout.{next}"));
                    names.push(name.clone());
                    name
                })
                .clone(),
        )
    });
    let mut fields = fields
        .into_iter()
        .map(|(arrow, slots)| Ty::Tuple(vec![arrow.substitute(&binders), Ty::Tuple(slots.clone())]))
        .collect::<Vec<_>>();
    fields.sort();
    Ty::applied("#fields", [Ty::Tuple(names), original, Ty::Tuple(fields)])
}

pub(crate) struct FieldLayout {
    params: Subst,
    entries: Option<Entries>,
}
impl FieldLayout {
    pub(crate) fn new(d: &Data, t: &Ty) -> Self {
        let arguments = |ty: &Ty| {
            d.params
                .iter()
                .map(Ty::name)
                .zip(ty.parts().1.into_iter().cloned())
                .collect()
        };
        if let Ty::App(_, metadata) = t
            && metadata.root() == "#fields"
            && let [Ty::Tuple(names), original, Ty::Tuple(fields)] = metadata.parts().1.as_slice()
        {
            let open = names
                .iter()
                .enumerate()
                .map(|(i, n)| (n.clone(), Ty::Var(i as u32)))
                .collect();
            let entries = fields
                .iter()
                .map(|field| {
                    let Ty::Tuple(pair) = field else {
                        unreachable!()
                    };
                    let Ty::Tuple(slots) = &pair[1] else {
                        unreachable!()
                    };
                    (pair[0].substitute(&open), slots.clone())
                })
                .collect();
            return Self {
                params: arguments(&original.substitute(&open)),
                entries: Some(entries),
            };
        }
        Self {
            params: arguments(t),
            entries: None,
        }
    }
    pub(crate) fn fields(&self, w: &LayoutContext<'_>, fields: &[Ty]) -> Vec<Ty> {
        fields
            .iter()
            .map(|x| {
                let field = x.field_type(&self.params);
                if matches!(field, Ty::Forall(..))
                    && let Some(rank) = &w.field_layouts
                {
                    return Ty::adapter_table(rank.slots(&field).to_vec());
                }
                if let Some(entries) = &self.entries {
                    physical(w, &field, entries)
                } else if matches!(field, Ty::Tuple(..))
                    && field.quantified()
                    && w.field_layouts.is_some()
                {
                    physical(w, &field, &Entries::new())
                } else {
                    field
                }
            })
            .collect()
    }
}

pub(crate) fn variants(w: &LayoutContext<'_>, t: &Ty, at: usize) -> Result<Vec<(String, Vec<Ty>)>> {
    let d = w
        .data
        .get(t.root())
        .ok_or_else(|| unsupported(at, format!("no layout for {t}")))?;
    let layout = FieldLayout::new(d, t);
    Ok(d.variants
        .iter()
        .map(|(tag, fields)| (format!("{}{tag}", d.head.module), layout.fields(w, fields)))
        .collect())
}
/// Derive the physical tuple from the same private signature checked in
/// the standard library. The public nominal types remain opaque to clients.
pub(crate) fn storage(w: &World, t: &Ty, at: usize) -> Result<Ty> {
    let name = if t.root() == "Graph" {
        "#graph.unpack"
    } else {
        "#graph.parts"
    };
    let (args, output) = w.names[name].ty.split(1);
    let mut solver = w.solver.isolated();
    solver.unify(&args[0], t, at)?;
    Ok(solver.resolve(&output))
}
pub(crate) fn managed(w: &World, t: &Ty) -> bool {
    matches!(t.root(), "Array" | "Text") || w.data.get(t.root()).is_some_and(|d| d.recursive)
}
pub(crate) fn payload(w: &LayoutContext<'_>, t: &Ty, at: usize) -> Result<Ty> {
    Ok(Ty::Tuple(payload_fields(w, t, at)?))
}
fn payload_fields(w: &LayoutContext<'_>, t: &Ty, at: usize) -> Result<Vec<Ty>> {
    let mut fields = vec![Ty::name("i32")];
    for (_, fs) in variants(w, t, at)? {
        fields.push(Ty::Tuple(fs))
    }
    Ok(fields)
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Layout {
    Integer(u8),
    F32,
    F64,
    Pointer,
    Product(Vec<Layout>),
    Vector(Box<Layout>, usize),
}

impl Layout {
    pub(crate) fn of(w: &LayoutContext<'_>, t: &Ty, at: usize) -> Result<Self> {
        Self::resolve(w, t, at, &mut BTreeSet::new())
    }
    pub(crate) fn compatible(w: &World, a: &Ty, b: &Ty, at: usize) -> bool {
        // A higher-rank parameter is lowered to a per-function dictionary
        // whose fields are discovered only during specialization.
        if matches!(a, Ty::Forall(..)) || matches!(b, Ty::Forall(..)) {
            return false;
        }
        let w = &w.layouts();
        a == b || matches!((Self::of(w,a,at),Self::of(w,b,at)), (Ok(x),Ok(y)) if x==y)
    }
    fn resolve(w: &LayoutContext<'_>, t: &Ty, at: usize, path: &mut BTreeSet<Ty>) -> Result<Self> {
        if matches!(t, Ty::Fn(..)) || t.root() == "dyn" {
            return Ok(Self::Product(vec![Self::Pointer, Self::Pointer]));
        }
        if managed(w, t) || matches!(t.root(), "Builder" | "File.Reader" | "File.Writer") {
            return Ok(Self::Pointer);
        }
        if path.len() >= 128 || !path.insert(t.clone()) {
            return Err(unsupported(at, format!("recursive layout for {t}")));
        }
        let result = Self::inline(w, t, at, path);
        path.remove(t);
        result
    }
    fn inline(w: &LayoutContext<'_>, t: &Ty, at: usize, path: &mut BTreeSet<Ty>) -> Result<Self> {
        let mut field = |x: &Ty| Self::resolve(w, x, at, path);
        let product = match t {
            Ty::Tuple(fields) => Some(fields.as_slice()),
            _ => t.adapter_fields().or_else(|| record(w, t)),
        };
        if let Some(fields) = product {
            return fields
                .iter()
                .map(field)
                .collect::<Result<_>>()
                .map(Self::Product);
        }
        Ok(match t.root() {
            "Graph" | "NodeId" => field(&storage(w, t, at)?)?,
            "#empty" => Self::Product(vec![]),
            "bool" => Self::Integer(1),
            "i8" | "u8" => Self::Integer(8),
            "i16" | "u16" => Self::Integer(16),
            "i32" | "u32" => Self::Integer(32),
            "i64" | "u64" | "isize" | "usize" | "Callback" => Self::Integer(64),
            "f32" => Self::F32,
            "f64" => Self::F64,
            "Simd" | "Mask" => {
                let (item, width) = t
                    .vector_shape()
                    .ok_or_else(|| unsupported(at, "invalid SIMD width"))?;
                let element = field(&item)?;
                if !matches!(element, Self::Integer(_) | Self::F32 | Self::F64) {
                    return Err(unsupported(at, "invalid SIMD element"));
                }
                Self::Vector(Box::new(element), width)
            }
            _ => Self::Product(
                payload_fields(w, t, at)?
                    .iter()
                    .map(field)
                    .collect::<Result<_>>()?,
            ),
        })
    }
}

/// Follow declarations as well as type arguments. For example, Wrapper(a)
/// may have a field of type a -> a without that arrow occurring in its name.
/// Each pair of recursive types has a single conversion in the native code.
#[derive(Default)]
pub(crate) struct InstanceShape {
    pub arrows: Vec<(Ty, Ty)>,
    pub schemes: Vec<(Ty, Ty)>,
    pub allocates: bool,
    /// A changing recursive application needs knowledge of the program's
    /// constructors. Logical consumers can conservatively walk the value.
    pub deferred: bool,
}

impl InstanceShape {
    pub fn analyze(w: &LayoutContext<'_>, from: &Ty, to: &Ty, at: usize) -> Result<Self> {
        Self::observed(w, from, to, at, None)
    }

    pub fn observed(
        w: &LayoutContext<'_>,
        from: &Ty,
        to: &Ty,
        at: usize,
        constructors: Option<&Constructors>,
    ) -> Result<Self> {
        let mut result = Self::default();
        let mut work = vec![(from.clone(), to.clone(), BTreeSet::new())];
        let mut seen = BTreeSet::new();
        while let Some((a, z, mut path)) = work.pop() {
            if a.vars().is_empty() || !seen.insert((a.clone(), z.clone())) {
                continue;
            }
            a.check_instantiation("polymorphic field", at)?;
            z.check_instantiation("polymorphic field", at)?;
            result.allocates |= a != z && managed(w, &a);
            if w.data.contains_key(a.root()) {
                // A declaration without function fields can only inherit
                // open arrows from arguments that reach a stored field.
                if w.data[a.root()].recursive
                    && a.root() == z.root()
                    && let Some(x) = crate::world::comparison::structural_parameters(w, &a)
                    && let Some(y) = crate::world::comparison::structural_parameters(w, &z)
                    && x.template == y.template
                {
                    work.extend(
                        x.stored
                            .into_iter()
                            .zip(y.stored)
                            .map(|((a, _), (z, _))| (a, z, path.clone())),
                    );
                    continue;
                }
                // A new application of the same recursive declaration can
                // generate an infinite sequence of distinct types. Only
                // payloads produced at this application need adapters.
                let nested = w.data[a.root()].recursive && !path.insert(a.root().to_owned());
                if nested && constructors.is_none() {
                    result.deferred = true;
                    continue;
                }
                let xs = variants(w, &a, at)?;
                let ys = variants(w, &z, at)?;
                for (k, ((_, x), (_, y))) in xs.into_iter().zip(ys).enumerate() {
                    if !nested || constructors.is_some_and(|c| c.contains(&a, k)) {
                        work.extend(x.into_iter().zip(y).map(|(a, z)| (a, z, path.clone())));
                    }
                }
            } else if matches!(a.root(), "Graph" | "NodeId") {
                work.push((storage(w, &a, at)?, storage(w, &z, at)?, path));
            } else {
                match (a, z) {
                    (a @ Ty::Fn(..), z) if z.adapter_fields().is_some() => {
                        result.arrows.extend(
                            z.adapter_fields()
                                .unwrap()
                                .iter()
                                .map(|f| (a.clone(), f.clone())),
                        );
                    }
                    (a @ Ty::Forall(..), z @ Ty::Forall(..)) => result.schemes.push((a, z)),
                    (a @ Ty::Fn(..), z @ Ty::Fn(..)) => result.arrows.push((a, z)),
                    (Ty::App(_, x), Ty::App(_, y)) => work.push((*x, *y, path)),
                    (Ty::Tuple(xs), Ty::Tuple(ys)) => {
                        work.extend(xs.into_iter().zip(ys).map(|(a, z)| (a, z, path.clone())))
                    }
                    _ => {}
                }
            }
        }
        Ok(result)
    }
}

/// A projected function may return a whole table after only a prefix
/// of its arguments. Carry that table in the demanded entry itself, so
/// its producer need not share inference variable IDs with the consumer.
pub(crate) fn entry(w: &LayoutContext<'_>, t: &Ty, layouts: &Entries) -> Ty {
    if let Ty::Fn(input, effects, result) = t {
        let out = match layouts.get(result) {
            Some(slots) => Ty::adapter_table(slots.clone()),
            None if matches!(**result, Ty::Fn(..)) => entry(w, result, layouts),
            None => *result.clone(),
        };
        return input.as_ref().clone().arrow(*effects.clone(), out);
    }
    physical(w, t, layouts)
}

/// Reattach a consumer's physical suffix to the corresponding logical
/// local arrow. The prefix remains available for ordinary specialization.
pub(crate) fn logical_entry(source: &Ty, slot: &Ty) -> (Ty, Option<(Ty, Vec<Ty>)>) {
    if let (Ty::Fn(_, _, rest), Ty::Fn(input, effects, result)) = (source, slot) {
        if let Some(entries) = result.adapter_fields() {
            return (
                input
                    .as_ref()
                    .clone()
                    .arrow(*effects.clone(), *rest.clone()),
                Some((*rest.clone(), entries.to_vec())),
            );
        }
        let (out, suffix) = logical_entry(rest, result);
        return (input.as_ref().clone().arrow(*effects.clone(), out), suffix);
    }
    (slot.clone(), None)
}
