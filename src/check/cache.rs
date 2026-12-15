//! Cache completed inference groups, including mutually recursive bodies.
//! Inputs are captured after untyped macro expansion. Outputs precede CTFE,
//! inlining and contract checking, which must still see the current bodies.
use super::*;
use std::sync::Arc;
mod environment;
use environment::Environment;
mod positions;
use positions::Positions;

#[derive(Clone, Default)]
pub(crate) struct Cache {
    snapshot: Option<Arc<Snapshot>>,
    pub reused: usize,
    pub inferred: usize,
}

struct Snapshot {
    scope: Environment,
    groups: Map<String, Arc<Group>>,
}

#[derive(Default)]
pub(super) struct Trace {
    inputs: Map<String, Function>,
    imports: Map<String, Symbol>,
    declared: Map<String, (Ty, Vec<Bound>, bool)>,
    protocols: Set<String>,
    spellings: Set<String>,
    pub typed_macro: bool,
}

impl Trace {
    pub fn protocol(&mut self, name: &str) {
        self.protocols.insert(name.to_owned());
    }
    pub fn lookup(&mut self, name: &str) {
        let spelling = environment::spelling(name);
        if !self.spellings.contains(spelling) {
            self.spellings.insert(spelling.to_owned());
        }
    }
    pub fn dynamic_types(&mut self, ty: &Ty) {
        match ty {
            Ty::App(head, class) if matches!(&**head, Ty::Name(n) if n=="dyn") => {
                self.protocol(class.root())
            }
            Ty::App(head, arg) => {
                self.dynamic_types(head);
                self.dynamic_types(arg);
            }
            Ty::Tuple(items) => items.iter().for_each(|item| self.dynamic_types(item)),
            Ty::Fn(input, _, output) => {
                self.dynamic_types(input);
                self.dynamic_types(output);
            }
            Ty::Forall(_, body) => self.dynamic_types(body),
            _ => {}
        }
    }
    pub fn declaration(&mut self, key: &str, f: &Function, ty: &Ty) {
        self.declared
            .entry(key.into())
            .or_insert_with(|| (ty.clone(), f.requires.clone(), f.head.public));
    }
    pub fn observe(&mut self, w: &World, name: &str) {
        if self.inputs.contains_key(name) {
            // A pending symbol belongs to this group, not its imports.
            return;
        }
        if let Some(symbol) = w.names.get(name) {
            self.imports
                .entry(name.into())
                .or_insert_with(|| symbol.clone());
        } else {
            self.inputs.insert(name.into(), w.functions[name].clone());
        }
    }
    fn matches_dependencies(&self, w: &World) -> bool {
        self.inputs.keys().all(|key| !w.names.contains_key(key))
            && self.declared.iter().all(|(name, (ty, bounds, public))| {
                w.functions.get(name).is_some_and(|f| {
                    f.sig.as_ref() == Some(ty) && &f.requires == bounds && &f.head.public == public
                })
            })
            && self
                .imports
                .iter()
                .all(|(key, s)| w.names.get(key).is_some_and(|live| same_scheme(s, live)))
    }
}

// Compare the same fresh instantiation that lookup would see. Solver IDs
// can move after an unrelated edit without changing the imported scheme.
fn same_scheme(a: &Symbol, b: &Symbol) -> bool {
    if a == b {
        return true;
    }
    let fresh = |s: &Symbol| Solver::default().instantiate(&s.ty, &s.bounds, &Set::new());
    a.module == b.module
        && a.public == b.public
        && a.arity == b.arity
        && a.origin == b.origin
        && a.evidence == b.evidence
        && a.rows == b.rows
        && fresh(a) == fresh(b)
}

struct Group {
    trace: Trace,
    results: Map<String, (Function, Symbol)>,
    substitutions: Fragment,
    warnings: Vec<Error>,
}

impl Group {
    fn record(w: &World, trace: Trace, start: u32, warnings: usize) -> Self {
        let results = trace
            .inputs
            .keys()
            .map(|key| {
                (
                    key.clone(),
                    (w.functions[key].clone(), w.names[key].clone()),
                )
            })
            .collect();
        Self {
            trace,
            results,
            substitutions: w.solver.fragment(start),
            warnings: w.warnings[warnings..].to_vec(),
        }
    }
    fn restore(&self, w: &mut World, positions: &Positions) -> Result<()> {
        let rename = w.solver.replay(&self.substitutions);
        for (key, (source, signature)) in &self.results {
            let (mut f, mut symbol) = (source.clone(), signature.clone());
            positions.apply(&mut f)?;
            symbol.rows.relocate(|at| positions.at(at));
            if !rename.is_empty() {
                symbol.ty = symbol.ty.substitute(&rename);
                symbol.rows = symbol.rows.instantiate(&Solver::default(), &rename);
                for ob in &mut symbol.evidence {
                    *ob = ob.map(|t| t.substitute(&rename));
                }
                for (_, t) in &mut symbol.bounds {
                    *t = t.substitute(&rename);
                }
                if let Body::Arms(arms) = &mut f.body {
                    for arm in arms {
                        for e in arm.guard.iter_mut().chain([&mut arm.body]) {
                            rebase(e, &rename)?;
                        }
                    }
                }
            }
            w.names.insert(key.clone(), symbol);
            w.functions.insert(key.clone(), f);
        }
        w.warnings
            .extend(self.warnings.iter().cloned().map(|mut warning| {
                warning.at = positions.at(warning.at);
                warning
            }));
        Ok(())
    }
}

fn rebase(e: &mut Expr, rename: &Subst) -> Result<()> {
    crate::recurse(|| {
        e.ty = e.ty.substitute(rename);
        if let Node::Let(_, Some(ty), _, _) = &mut e.node {
            *ty = ty.substitute(rename);
        }
        e.visit_mut(&mut |child| rebase(child, rename))
    })
}

impl Cache {
    pub(super) fn infer(&mut self, w: &mut World, mut macros: Option<&mut Expander>) -> Result<()> {
        let scope = Environment::capture(w);
        let prior = self.snapshot.as_ref().and_then(|snapshot| {
            let changed = scope.changed(&snapshot.scope)?;
            Some((&snapshot.groups, changed))
        });
        let mut groups = Map::new();
        let mut reused = 0;
        for name in &scope.functions {
            if w.names.contains_key(name) {
                continue;
            }
            if let Some((previous, changed)) = &prior
                && let Some(group) = previous.get(name)
                && !changed.affects(&group.trace)
                && group.trace.matches_dependencies(w)
                && let Some(positions) = Positions::between(&group.trace.inputs, w)?
            {
                group.restore(w, &positions)?;
                reused += group.results.len();
                groups.insert(name.clone(), group.clone());
                continue;
            }
            let start = w.solver.checkpoint();
            let warnings = w.warnings.len();
            let mut trace = Trace::default();
            w.infer_fn(name, macros.as_deref_mut(), Some(&mut trace))?;
            // Typed macros consume expansion fuel and generate fresh bindings.
            // Execute them every time so replay cannot bypass either operation.
            if !trace.typed_macro {
                let group = Group::record(w, trace, start, warnings);
                groups.insert(name.clone(), Arc::new(group));
            }
        }
        self.inferred = scope.functions.len() - reused;
        self.reused = reused;
        self.snapshot = Some(Arc::new(Snapshot { scope, groups }));
        Ok(())
    }
}
