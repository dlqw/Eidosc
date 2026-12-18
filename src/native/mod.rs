mod calls;
mod dynamic;
mod expressions;
mod matching;
mod partials;
mod poly;
mod reify;
mod scalar;
mod tuples;
use crate::representation::FieldLayout;
use crate::{ast::*, solve::Subst, types::Ty, world::*};
use std::collections::{BTreeMap as Map, BTreeSet as Set};
use std::fmt::Write;

fn fixed(ty: &Ty) -> Option<crate::numeric::Integer> {
    crate::numeric::Integer::of(ty).filter(|i| !matches!(i.bits, 8 | 16 | 32 | 64 | 128))
}

fn fixed_literal(ty: &Ty, literal: &str) -> Option<String> {
    let int = fixed(ty)?;
    let value = literal.parse::<num_bigint::BigInt>().ok()?;
    let residue = value & ((num_bigint::BigInt::from(1) << int.bits) - 1u32);
    let mut bytes = residue.to_bytes_le().1;
    let count = int.bits.div_ceil(8);
    bytes.resize(count as usize, 0);
    Some(format!(
        "Fixed::<{count},{},{}>({bytes:?})",
        int.bits, int.signed
    ))
}

fn join(xs: impl IntoIterator<Item = String>) -> String {
    xs.into_iter().collect::<Vec<_>>().join(",")
}
fn tuple(xs: impl IntoIterator<Item = String>) -> String {
    let s = join(xs);
    if s.is_empty() {
        "()".into()
    } else {
        format!("({s},)")
    }
}
fn label(n: &str) -> &str {
    n.rsplit('.').next().unwrap()
}
fn symbol(n: &str) -> String {
    format!("ed_{}", n.replace('.', "__"))
}

type Key = (String, Ty);
pub struct Unit {
    pub source: String,
    pub(crate) simd: Vec<crate::simd::Requirement>,
    pub(crate) executable: bool,
}

struct RecursiveType {
    name: String,
    ty: Ty,
    layouts: Map<Ty, Vec<Ty>>,
}

struct Native<'a> {
    w: &'a crate::representation::LayoutContext<'a>,
    ir: &'a crate::ir::Module,
    rank: crate::ir::Indirect,
    layouts: Map<Ty, Vec<Ty>>,
    inherited: Map<Key, Map<Ty, Vec<Ty>>>,
    conversions: Map<(Ty, Ty), reify::Job>,
    expansion_error: Option<Error>,
    types: Map<Ty, String>,
    jobs: Map<Key, String>,
    pending: Vec<Key>,
    recursive_types: Vec<RecursiveType>,
    node_tags: crate::representation::Constructors,
    out: String,
    simd: Vec<crate::simd::Requirement>,
    wide_tuples: Set<usize>,
    net: bool,
    locales: bool,
    deflate: bool,
    zones: bool,
    unicode: bool,
    counter: usize,
}
impl World {
    pub fn native(&self, ir: &crate::ir::Module, entry: Option<&str>) -> Result<Unit> {
        let mut rank = crate::ir::Indirect::default();
        loop {
            let previous = rank.clone();
            let (unit, next) = self.native_pass(ir, entry, rank)?;
            if previous == next {
                return Ok(unit);
            }
            rank = next;
        }
    }
    fn native_pass(
        &self,
        ir: &crate::ir::Module,
        entry: Option<&str>,
        rank: crate::ir::Indirect,
    ) -> Result<(Unit, crate::ir::Indirect)> {
        let mut genr = Native {
            rank,
            w: &self.layouts(),
            ir,
            layouts: Map::new(),
            inherited: Map::new(),
            conversions: Map::new(),
            expansion_error: None,
            types: Map::new(),
            jobs: Map::new(),
            pending: vec![],
            recursive_types: vec![],
            node_tags: Default::default(),
            wide_tuples: Set::new(),
            net: false,
            locales: false,
            deflate: false,
            zones: false,
            unicode: false,
            counter: 0,
            simd: vec![],
            out: format!(
                "#![allow(dead_code,non_snake_case,non_camel_case_types,unused_variables,unused_parens,unused_mut,unreachable_code,unused_must_use,unused_imports,dropping_copy_types)]\n{}\n",
                concat!(
                    "mod parallel {\n",
                    include_str!("../parallel.rs"),
                    "\n}\nmod file_io {\n",
                    include_str!("../file_io.rs"),
                    "\n}\n",
                    "mod random {\n",
                    include_str!("../../runtime/random.rs"),
                    "\n}\n",
                    "mod system {\n",
                    include_str!("../../runtime/system.rs"),
                    "\n}\n",
                    "mod clock {\n",
                    include_str!("../../runtime/clock.rs"),
                    "\n}\n",
                    "mod graph {\n",
                    include_str!("../graph.rs"),
                    "\n}\nuse graph::{Graph,NodeId};\n",
                    "mod integer {\n",
                    include_str!("../../runtime/integer.rs"),
                    "\n}\n",
                    include_str!("fixed.rs"),
                    "\n",
                    include_str!("runtime.rs")
                )
            ),
        };
        for (key, f) in &self.functions {
            if f.head.native_root() && self.names[key].ty.vars().is_empty() {
                genr.function(key, &self.names[key].ty);
            }
        }
        if let Some(key) = entry {
            let signature = self.entry_signature(key)?;
            let out = signature.split(1).1;
            let name = genr.function(key, &signature);
            if out == Ty::name("Process.Status") {
                let ty = genr.rust_ty(&out);
                writeln!(genr.out, "fn main()->std::process::ExitCode {{ let {ty}::StatusCode(code)={name}(()); std::process::ExitCode::from(code) }}").unwrap();
            } else {
                let action = if out == Ty::unit() {
                    format!("{name}(());")
                } else if let Ty::Forall(_, body) = &out {
                    if matches!(**body, Ty::Fn(..)) {
                        format!("let _ = {name}(());println!(\"<function>\");")
                    } else {
                        if let Some(witness) = genr.rank.display_witness(self, &out, 0)? {
                            genr.rank.require(&out, &[witness], 0)?;
                        }
                        format!("println!(\"{{:?}}\",{name}(()).0);")
                    }
                } else {
                    format!("println!(\"{{:?}}\",{name}(()));")
                };
                writeln!(genr.out, "fn main(){{{action}}}").unwrap();
            }
        }
        while let Some((n, t)) = genr.pending.pop() {
            if !self.names[&n].ty.vars().is_empty() {
                t.check_instantiation(&n, self.functions[&n].head.at)?;
            }
            genr.emit_fn(&n, &t)?;
            if let Some(err) = genr.expansion_error.take() {
                return Err(err);
            }
        }
        genr.emit_conversions()?;
        // All variants referenced by constructors, conversions and
        // patterns are known now. Only their fields require definitions.
        while let Some(RecursiveType { name, ty, layouts }) = genr.recursive_types.pop() {
            genr.layouts = layouts;
            genr.define_adt(&name, &ty);
            if let Some(err) = genr.expansion_error.take() {
                return Err(err);
            }
        }
        if genr.types.keys().any(|ty| ty.root() == "Callback") {
            genr.out.push_str(concat!(
                "\nmod registry {\n",
                include_str!("../registry.rs"),
                "\n}\n",
                include_str!("registration.rs")
            ));
        }
        if genr.net {
            genr.out.push_str(concat!(
                "\nmod net {\n",
                include_str!("../../runtime/net.rs"),
                "\n}\n"
            ));
        }
        if genr.locales {
            genr.out.push_str(concat!(
                "\nmod locales_core {\n",
                include_str!("../../runtime/locales_data.rs"),
                "\n",
                include_str!("../../runtime/locales.rs"),
                "\n}\n"
            ));
        }
        if genr.deflate {
            genr.out.push_str(concat!(
                "\nmod deflate {\n",
                include_str!("../../runtime/deflate.rs"),
                "\n}\n"
            ));
        }
        if genr.zones {
            genr.out.push_str(concat!(
                "\nmod zones_core {\n",
                include_str!("../../runtime/zones_data.rs"),
                "\n",
                include_str!("../../runtime/zones.rs"),
                "\n}\n"
            ));
        }
        if genr.unicode {
            genr.out.push_str(concat!(
                "\nmod unicode_core {\n",
                include_str!("../../runtime/unicode_data.rs"),
                "\n",
                include_str!("../../runtime/unicode.rs"),
                "\n}\n"
            ));
        }
        Ok((
            Unit {
                source: genr.out,
                simd: genr.simd,
                executable: entry.is_some(),
            },
            genr.rank,
        ))
    }
}
impl Native<'_> {
    fn fresh(&mut self) -> String {
        self.counter += 1;
        format!("v{}", self.counter)
    }
    fn function(&mut self, n: &str, t: &Ty) -> String {
        let key = (n.to_owned(), t.clone());
        if let Some(name) = self.jobs.get(&key) {
            return name.clone();
        }
        let name = if self.w.names[n].ty.vars().is_empty() && !n.starts_with('#') {
            symbol(n)
        } else {
            format!("specialized_{}", self.jobs.len())
        };
        if !self.layouts.is_empty() && !t.vars().is_empty() {
            let vars = t.vars();
            let inherited = self
                .layouts
                .iter()
                .filter(|(f, _)| f.vars().is_subset(&vars))
                .map(|(f, entries)| (f.clone(), entries.clone()))
                .collect();
            self.inherited.insert(key.clone(), inherited);
        }
        self.jobs.insert(key.clone(), name.clone());
        self.pending.push(key);
        name
    }
    fn emit_fn(&mut self, n: &str, t: &Ty) -> Result<()> {
        let f = &self.w.functions[n];
        if f.head.has("vtable") || f.head.has("byRef") || f.head.has("indirect") {
            return Err(crate::ast::Error::new(
                "E600",
                f.head.at,
                "native indirect bindings require LLVM",
            ));
        }
        if f.head.address_declaration() || f.head.has("host") {
            return Err(crate::ast::Error::new(
                "E600",
                f.head.at,
                "native storage and host services require freestanding LLVM",
            ));
        }
        let sym = &self.w.names[n];
        let name = self.jobs[&(n.into(), t.clone())].clone();
        let (params, result) = t.split(sym.arity);
        let mut solver = self.w.solver.clone();
        solver.unify(&sym.ty, t, f.head.at)?;
        self.layouts = self
            .inherited
            .remove(&(n.into(), t.clone()))
            .unwrap_or_default();
        if let Some(body) = self.ir.bodies.get(n) {
            self.prepare_layouts(body, &solver, &params)?;
        }
        let mut arms = match &f.body {
            Body::Arms(a) => a.clone(),
            _ => vec![],
        };
        for a in &mut arms {
            for x in a.guard.iter_mut().chain([&mut a.body]) {
                partials::simplify(x, self.w, &mut 0)?;
                specialize(x, &solver)?
            }
        }
        let args = join(
            params
                .iter()
                .enumerate()
                .filter(|(_, x)| !matches!(sym.origin, Origin::Foreign) || **x != Ty::unit())
                .map(|(i, x)| format!("a{i}:{}", self.rust_ty(x))),
        );
        let ret = self.rust_ty(&result);
        if let Body::Foreign = &f.body {
            writeln!(
                self.out,
                "unsafe extern \"C\" {{#[link_name={:?}] fn {name}({args})->{ret};}}",
                f.head.name
            )
            .unwrap();
            return Ok(());
        }
        let names = (0..sym.arity).map(|i| format!("a{i}")).collect::<Vec<_>>();
        let body = self.branches(
            &arms,
            &params,
            &names,
            &Env::default(),
            Some((n, t)),
            &result,
        )?;
        let exported = f.head.native_root();
        let attrs = if f.head.has("export") {
            "#[unsafe(no_mangle)] pub extern \"C\" "
        } else if exported {
            "#[unsafe(no_mangle)] pub "
        } else {
            "#[inline] "
        };
        if f.head.has("requireSimd") {
            self.simd.push(crate::simd::Requirement::from_ir(
                self.w,
                name.clone(),
                &self.ir.bodies[n],
            ))
        }
        writeln!(self.out, "{attrs}fn {name}({args})->{ret}{{{body}}}").unwrap();
        Ok(())
    }
    fn rust_ty(&mut self, t: &Ty) -> String {
        if let Some(i) = fixed(t) {
            return format!("Fixed<{},{},{}>", i.bits.div_ceil(8), i.bits, i.signed);
        }
        if matches!(t, Ty::Forall(..)) {
            let slots = self.rank.slots(t);
            return tuple(slots.iter().map(|entry| self.rust_ty(entry)));
        }
        if let Some(entries) = t.adapter_fields() {
            return tuple(entries.iter().map(|entry| self.rust_ty(entry)));
        }
        if let Some(entries) = self.layouts.get(t).cloned() {
            return tuple(entries.iter().map(|entry| self.rust_ty(entry)));
        }
        match t {
            Ty::Fn(a, _, b) => return format!("Fun<{},{}>", self.rust_ty(a), self.rust_ty(b)),
            Ty::Tuple(ts) => {
                let fields = ts
                    .iter()
                    .map(|x| {
                        let repr = self.rust_ty(x);
                        if matches!(x, Ty::Forall(..)) {
                            format!("PolyField<{repr}>")
                        } else {
                            repr
                        }
                    })
                    .collect();
                return self.tuple_type(fields);
            }
            Ty::Var(_) => return "std::convert::Infallible".into(),
            Ty::Forall(_, _) | Ty::Hole => return "()".into(),
            _ => {}
        }
        let (head, xs) = t.parts();
        let n = t.root();
        match n {
            "Callback" => {
                if let Some(known) = self.types.get(t) {
                    return known.clone();
                }
                let signature = self.rust_ty(xs[0]);
                let repr = format!("Callback<{signature},{}>", self.types.len());
                self.types.insert(t.clone(), repr.clone());
                repr
            }
            "#empty" => "std::convert::Infallible".into(),
            "Text" => "String".into(),
            "File.Reader" | "File.Writer" => "Arc<std::sync::Mutex<std::fs::File>>".into(),
            "Async.Shared" => format!(
                "Arc<(std::sync::Mutex<Option<{}>>,std::sync::Condvar)>",
                self.rust_ty(xs[0])
            ),
            "Builder" => format!("Arc<std::sync::Mutex<Vec<{}>>>", self.rust_ty(xs[0])),
            "dyn" => self.dyn_type(t),
            "Mask" => format!("Simd<bool,{}>", xs[0]),
            // Eidos partially applies the error type; Rust places it last.
            "Result" => format!("Result<{},{}>", self.rust_ty(xs[1]), self.rust_ty(xs[0])),
            "Graph" | "Array" | "Option" | "Simd" => {
                format!("{n}<{}>", join(xs.into_iter().map(|x| self.rust_ty(x))))
            }
            _ if self.w.data.contains_key(n) => self.adt(t),
            _ if matches!(head, Ty::Var(_)) => "()".into(),
            _ => n.to_owned(),
        }
    }
    fn adt(&mut self, t: &Ty) -> String {
        let key = crate::representation::physical(self.w, t, &self.layouts);
        if let Some(n) = self.types.get(&key) {
            return n.clone();
        }
        let d = &self.w.data[t.root()];
        if let Err(err) = t.check_instantiation(t.root(), d.head.at) {
            self.expansion_error = Some(err);
            return String::new();
        }
        let name = format!("D{}", self.types.len());
        let recursive = d.recursive;
        let ty = if recursive {
            format!("Shared<{name}>")
        } else {
            name.clone()
        };
        self.types.insert(key, ty.clone());
        if recursive {
            let vars = t.vars();
            let layouts = self
                .layouts
                .iter()
                .filter(|(f, _)| !vars.is_disjoint(&f.vars()))
                .map(|(f, slots)| (f.clone(), slots.clone()))
                .collect();
            self.recursive_types.push(RecursiveType {
                name,
                ty: t.clone(),
                layouts,
            });
        } else {
            self.define_adt(&name, t);
        }
        ty
    }

    fn define_adt(&mut self, name: &str, t: &Ty) {
        let d = &self.w.data[t.root()];
        let recursive = d.recursive;
        let key = crate::representation::physical(self.w, t, &self.layouts);
        let custom_debug = !d.opaque && d.stores_schemes();
        let logical = self.w.equatable(t)
            && match t.root() {
                "Queue.Queue" => {
                    // Make the Cons variant available even for empty queues.
                    let list = FieldLayout::new(d, t).fields(self.w, &d.variants[0].1)[0].clone();
                    let (cons, _) = self.variant(&list, "Cons");
                    writeln!(
                        self.out,
                        r#"impl PartialEq for {name} {{
                    fn eq(&self, other: &Self) -> bool {{
                        let (Self::Parts(a,b,n), Self::Parts(c,d,m)) = (self, other);
                        if n != m {{ return false }}
                        macro_rules! items {{ ($front:expr,$back:expr) => {{{{
                            let mut items = Vec::new();
                            for (side,list) in [$front, $back].into_iter().enumerate() {{
                                let start = items.len();
                                let mut node = &**list;
                                while let {cons}(v,next) = node {{
                                    items.push(v);
                                    node = &**next;
                                }}
                                if side == 1 {{ items[start..].reverse(); }}
                            }}
                            items
                        }}}} }}
                        items!(a,b) == items!(c,d)
                    }}
                }}"#
                    )
                    .unwrap();
                    true
                }
                "Dict.Map" if self.node_tags.contains(&key, 1) => {
                    writeln!(
                        self.out,
                        r#"impl PartialEq for {name} {{
                    fn eq(&self, other: &Self) -> bool {{
                        macro_rules! entries {{ ($root:expr) => {{{{
                            let mut items = Vec::new();
                            let mut stack = Vec::new();
                            let mut node = $root;
                            loop {{
                                while let Self::Node(k,v,l,r,_,_) = node {{
                                    stack.push((k,v,&**r));
                                    node = &**l;
                                }}
                                let Some((k,v,r)) = stack.pop() else {{ break }};
                                items.push((k,v));
                                node = r;
                            }}
                            items
                        }}}} }}
                        entries!(self) == entries!(other)
                    }}
                }}"#
                    )
                    .unwrap();
                    true
                }
                _ => false,
            };
        let mut debug = String::new();
        let mut variants = vec![];
        let mut drain = String::new();
        let layout = FieldLayout::new(d, t);
        for (tag, (v, fs)) in d.variants.iter().enumerate() {
            if recursive && !fs.is_empty() && !self.node_tags.contains(&key, tag) {
                continue;
            }
            let fields = layout.fields(self.w, fs);
            if custom_debug
                && let Err(error) = self.debug_variant(&mut debug, v, &fields, d.head.at)
            {
                self.expansion_error = Some(error);
                return;
            }
            let types = crate::recurse(|| join(fields.iter().map(|x| self.rust_ty(x))));
            variants.push(if fields.is_empty() {
                format!("{v}()")
            } else {
                format!("{v}({types})")
            });
            if recursive {
                let args = join((0..fs.len()).map(|i| format!("x{i}")));
                let edges = fields
                    .iter()
                    .enumerate()
                    .filter(|(_, ft)| *ft == t)
                    .map(|(i, _)| format!("x{i}.detach(work);"))
                    .collect::<String>();
                write!(drain, "Self::{v}({args})=>{{{edges}}},").unwrap()
            }
        }
        if variants.is_empty() {
            debug.push_str("_=>match *self {},");
            drain.push_str("_=>match *self {},");
        }
        if d.head.attrs.get("repr").is_some_and(|a| a == &["C"]) {
            let fs = layout.fields(self.w, &d.variants[0].1);
            let ty = join(fs.iter().map(|x| self.rust_ty(x)));
            writeln!(
                self.out,
                "#[repr(C)] #[derive(Clone,Copy{},PartialEq)] pub struct {name}({ty});",
                if d.opaque { "" } else { ",Debug" }
            )
            .unwrap()
        } else {
            writeln!(
                self.out,
                "#[derive(Clone{}{})] pub enum {name}{{{}}}",
                if custom_debug || d.opaque {
                    ""
                } else {
                    ",Debug"
                },
                if !logical && self.w.equatable(t) {
                    ",PartialEq"
                } else {
                    ""
                },
                variants.join(",")
            )
            .unwrap()
        }
        if d.opaque {
            writeln!(self.out, r#"impl std::fmt::Debug for {name} {{ fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result {{f.write_str("<opaque>")}} }}"#).unwrap();
        } else if custom_debug {
            writeln!(self.out, "impl std::fmt::Debug for {name} {{ fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result {{match self {{{debug}}}}} }}").unwrap();
        }
        if recursive {
            writeln!(self.out,"impl Edges for {name}{{fn drain(&mut self,work:&mut Vec<Arc<Self>>){{match self{{{drain}}}}}}}").unwrap()
        }
    }
    fn variant(&mut self, t: &Ty, tag: &str) -> (String, bool) {
        if matches!(t.root(), "Option" | "Result") {
            return (label(tag).into(), false);
        }
        let ty = self.rust_ty(t);
        let d = &self.w.data[t.root()];
        if d.head.has("repr") {
            return (ty, false);
        }
        let name = ty
            .strip_prefix("Shared<")
            .and_then(|x| x.strip_suffix('>'))
            .unwrap_or(&ty);
        if d.recursive {
            let index = d
                .variants
                .iter()
                .position(|(v, _)| v == label(tag))
                .expect("checked variant");
            let key = crate::representation::physical(self.w, t, &self.layouts);
            self.node_tags.register(&key, index);
        }
        (format!("{name}::{}", label(tag)), d.recursive)
    }
}
fn specialize(e: &mut Expr, solver: &crate::solve::Solver) -> Result<()> {
    e.ty = solver.resolve(&e.ty);
    e.visit_mut(&mut |x| specialize(x, solver))
}
#[derive(Default, Clone)]
struct Env {
    values: Map<String, String>,
    schemes: Map<String, Ty>,
    polymorphic: Map<String, Expr>,
    last: Set<String>,
}
impl Env {
    fn read(&mut self, n: &str) -> Option<String> {
        let x = self.values.get(n)?;
        Some(if self.last.remove(n) {
            x.clone()
        } else {
            format!("({x}).clone()")
        })
    }
}
