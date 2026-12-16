//! Scalar comparisons and equality of fields have different result contracts.
//! A SIMD field contributes one bool to the enclosing structural comparison,
//! whereas comparing two vectors directly produces a mask.
use super::*;
mod parameters;
pub(crate) use parameters::profile as structural_parameters;

pub(crate) const EQUALITY: &str = "#Equatable";
pub(crate) const ORDER: &str = "#Ordered";
pub(crate) const FIELD: &str = "#StructuralEq";

pub(crate) fn sealed(name: &str) -> bool {
    matches!(name, EQUALITY | ORDER | FIELD)
}

pub(crate) fn implies(stronger: &str, weaker: &str) -> bool {
    matches!(
        (stronger, weaker),
        (ORDER, EQUALITY | FIELD) | (EQUALITY, FIELD)
    )
}

fn scalar(t: &Ty) -> bool {
    matches!(t.root(), "bool" | "Text" | "f32" | "f64") || crate::numeric::Integer::domain(t)
}

impl World {
    /// Reduce structural equality to obligations on abstract fields. Use the
    /// instantiated field types, including applications of higher-kinded
    /// parameters. Phantom parameters have no bearing on the result.
    pub(crate) fn comparison(&self, class: &str, ty: &Ty, at: usize) -> Result<Vec<Bound>> {
        // Check shallow payloads before following a changing recursive edge.
        // Otherwise a non-comparable field can be hidden behind the depth limit.
        let mut pending = std::collections::VecDeque::from([(class, ty.clone())]);
        let mut seen = BTreeSet::new();
        let mut bounds = vec![];
        while let Some((kind, t)) = pending.pop_front() {
            if !t.within_resolution_budget() {
                return Err(Error::new(
                    "E303",
                    at,
                    format!("unbounded structural equality for {ty}"),
                ));
            }
            if scalar(&t) || !seen.insert((kind, t.clone())) {
                continue;
            }
            if matches!(t.parts().0, Ty::Var(_)) {
                bounds.push((kind.into(), t));
                continue;
            }
            if kind == ORDER {
                return Err(Error::new(
                    "E202",
                    at,
                    format!("ordering requires scalar operands, found {t}"),
                ));
            }
            match t.root() {
                "Simd" if kind == FIELD => {}
                "Simd" => {
                    return Err(Error::new(
                        "E202",
                        at,
                        format!("comparing {t} produces a mask, expected bool"),
                    ));
                }
                "Mask" | "NodeId" => {}
                "Array" => pending.push_back((FIELD, t.parts().1[0].clone())),
                name if self.data.contains_key(name) => {
                    if self.data[name].recursive
                        && let Some(profile) = parameters::profile(self, &t)
                    {
                        pending.extend(profile.stored.into_iter().map(|(arg, _)| (FIELD, arg)));
                        continue;
                    }
                    if self.data[name].recursive && parameters::open_recursion(self, &t, at)? {
                        // Retain one obligation on the whole declaration. Selection
                        // of a concrete constructor will rerun the profile above.
                        bounds.push((FIELD.into(), t));
                        continue;
                    }
                    let variants = crate::representation::variants(&self.layouts(), &t, at)?;
                    pending.extend(
                        variants
                            .into_iter()
                            .flat_map(|(_, fields)| fields)
                            .map(|x| (FIELD, x)),
                    );
                }
                _ => match t {
                    Ty::Tuple(xs) => pending.extend(xs.into_iter().map(|x| (FIELD, x))),
                    _ => {
                        return Err(Error::new(
                            "E202",
                            at,
                            format!("cannot compare {ty}: unsupported field type {t}"),
                        ));
                    }
                },
            }
        }
        Ok(bounds)
    }

    pub(crate) fn equatable(&self, t: &Ty) -> bool {
        self.comparison(FIELD, t, 0)
            .is_ok_and(|bounds| bounds.is_empty())
    }
}

/// Only equal pointer ABIs can transfer control directly to another
/// constructor's comparison. Array elements still have a pending loop.
pub(crate) fn tail_field(w: &World, parent: &Ty, field: &Ty) -> bool {
    crate::representation::managed(w, parent) && crate::representation::managed(w, field)
}

type TagFilter<'a> = dyn Fn(&Ty, usize) -> bool + 'a;

impl World {
    /// The contract checker and emitter must agree on which comparisons
    /// may need temporary heap pages. A recursive value alone isn't enough:
    /// every cycle of tail transfers can run in bounded stack space.
    pub(crate) fn equality_scratch(&self, root: &Ty, bounds: &[Bound], at: usize) -> Result<bool> {
        self.storage_graph(root, bounds, at, None)
    }

    pub(crate) fn comparison_storage(
        &self,
        root: &Ty,
        at: usize,
        active: impl Fn(&Ty, usize) -> bool,
    ) -> Result<bool> {
        self.storage_graph(root, &[], at, Some(&active))
    }

    // For an open contract separate the recursive declaration from its
    // arguments. E.g. comparing N((a,a)) needs the body of N, plus the
    // comparison of (a,a) if N stores its parameter. No substitutions
    // accumulate along a recursive edge. The emitter instead knows exactly
    // which concrete applications and constructor tags can occur.
    fn template_edges(&self, t: &Ty) -> Option<Vec<(Ty, bool)>> {
        let data = self.data.get(t.root())?;
        if !data.recursive || data.params.is_empty() {
            return None;
        }
        let profile = parameters::profile(self, t)?;
        if profile.template == *t {
            return None;
        }
        let mut edges = vec![(profile.template, true)];
        for (arg, tail) in profile.stored {
            let last = tail && tail_field(self, t, &arg);
            edges.push((arg, last));
        }
        Some(edges)
    }

    fn storage_graph(
        &self,
        root: &Ty,
        bounds: &[Bound],
        at: usize,
        active: Option<&TagFilter<'_>>,
    ) -> Result<bool> {
        let mut graph = Map::new();
        let mut pending = vec![root.clone()];
        while let Some(t) = pending.pop() {
            if graph.contains_key(&t) || scalar(&t) {
                continue;
            }
            // Comparing logical entries needs temporary storage independent
            // of whether an individual list can be traversed in tail position.
            if matches!(t.root(), "Queue.Queue" | "Dict.Map") {
                return Ok(true);
            }
            t.check_instantiation("equality", at)?;
            if matches!(t.parts().0, Ty::Var(_)) {
                if bounds.iter().any(|(class, x)| {
                    x == &t
                        && matches!(
                            class.as_str(),
                            ORDER | "Num" | "#Integer" | "#ScalarInteger" | "#Floating"
                        )
                }) {
                    continue;
                }
                return Ok(true);
            }
            let mut children = vec![];
            if let Ty::Tuple(items) = &t {
                children.extend(items.iter().cloned().map(|x| (x, false)));
            } else if t.root() == "Array" {
                children.push((t.parts().1[0].clone(), false));
            } else if active.is_none()
                && let Some(edges) = self.template_edges(&t)
            {
                children = edges;
            } else if active.is_none()
                && self.data.get(t.root()).is_some_and(|d| d.recursive)
                && parameters::open_recursion(self, &t, at)?
            {
                return Ok(true);
            } else if self.data.contains_key(t.root()) {
                for (tag, (_, fields)) in crate::representation::variants(&self.layouts(), &t, at)?
                    .into_iter()
                    .enumerate()
                {
                    if active.is_some_and(|keep| !keep(&t, tag)) {
                        continue;
                    }
                    let len = fields.len();
                    for (i, field) in fields.into_iter().enumerate() {
                        let tail = i + 1 == len && tail_field(self, &t, &field);
                        children.push((field, tail));
                    }
                }
            }
            pending.extend(children.iter().map(|(field, _)| field.clone()));
            graph.insert(t, children);
        }
        let edges = graph
            .iter()
            .map(|(t, fields)| (t, fields.iter().map(|(field, _)| field).collect()))
            .collect();
        Ok(crate::components::cycles(&edges).iter().any(|group| {
            group.iter().any(|t| {
                graph[*t]
                    .iter()
                    .any(|(field, tail)| !tail && group.contains(field))
            })
        }))
    }
}
