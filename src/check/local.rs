//! Generalize the names of a single irrefutable binding together. All
//! components share the effect check, numeric defaults and outer environment.
use super::*;

impl Checker<'_> {
    pub(super) fn fixed_variables(&self, scope: &Scope) -> Set<Ty> {
        let mut fixed = self.groups.fixed(self.w);
        for local in scope.locals.values() {
            fixed.extend(
                self.w
                    .solver
                    .resolve(&local.ty)
                    .vars()
                    .difference(&local.parameters)
                    .cloned(),
            );
        }
        if let Some(t) = &scope.output {
            fixed.extend(self.w.solver.resolve(t).vars());
        }
        fixed
    }

    pub(super) fn generalize(
        &mut self,
        pattern: &Pat,
        scope: &Scope,
        inner: &mut Scope,
        numbers: usize,
        obligations: usize,
    ) {
        let mut names = Vec::new();
        pattern.names(&mut names);
        let bindings = names
            .into_iter()
            .map(|name| {
                let ty = self.w.solver.resolve(&inner.locals[&name].ty);
                (name, ty)
            })
            .collect::<Vec<_>>();
        if !bindings.iter().any(|(_, ty)| !ty.vars().is_empty()) {
            return;
        }
        let mut fixed = self.fixed_variables(scope);
        for (t, _, _) in &self.numbers[numbers..] {
            fixed.extend(self.w.solver.resolve(t).vars());
        }

        // A constraint may belong to several projected values. Attach
        // it to each relevant scheme, never just to the first name.
        let mut generalized = Set::new();
        let bounds = self
            .obligations
            .split_off(obligations)
            .into_iter()
            .map(|bound| bound.map(|ty| self.w.solver.resolve(ty)))
            .collect::<Vec<_>>();
        for (name, ty) in bindings {
            let vars = ty.vars().difference(&fixed).cloned().collect::<Set<_>>();
            if vars.is_empty() {
                continue;
            }
            let requirements = bounds
                .iter()
                .filter(|bound| bound.depends_on(&vars))
                .cloned()
                .collect();
            generalized.extend(vars.iter().cloned());
            inner.locals.insert(
                name,
                Local {
                    ty,
                    parameters: vars,
                    bounds: requirements,
                    rows: Default::default(),
                },
            );
        }
        self.obligations.extend(
            bounds
                .into_iter()
                .filter(|bound| !bound.depends_on(&generalized)),
        );
        self.quantified.extend(generalized);
    }
}

/// Information flows from consumers back to empty literals. An alias can
/// itself be generalized, so propagate evidence across all its uses.
#[derive(Default)]
pub(super) struct Instances {
    uses: Map<Ty, Vec<Ty>>,
    pub explicit: Set<Ty>,
}
impl Instances {
    pub fn record(&mut self, param: &Ty, fresh: &Ty) {
        self.uses
            .entry(param.clone())
            .or_default()
            .push(fresh.clone());
    }
    /// If all uses need the very same closed type, the producer can use
    /// that layout directly. Work from later consumers towards earlier
    /// definitions, including aliases whose own type was just determined.
    pub fn unique(&self, solver: &Solver) -> Subst {
        let mut closed = Subst::new();
        for (param, uses) in self.uses.iter().rev() {
            let mut types = uses
                .iter()
                .map(|ty| solver.resolve(&solver.resolve(ty).substitute(&closed)));
            if let Some(first) = types.next()
                && first.vars().is_empty()
                && types.all(|t| t == first)
            {
                closed.insert(param.clone(), first);
            }
        }
        closed
    }
    pub fn contextual(self, solver: &Solver, mut known: Set<Ty>) -> Set<Ty> {
        for parameter in self.explicit {
            known.extend(solver.resolve(&parameter).vars());
        }
        let mut missing = Map::new();
        let mut reverse: Map<Ty, Vec<Ty>> = Map::new();
        let mut ready = Vec::new();
        for (param, uses) in self.uses {
            let vars = solver.resolve(&Ty::Tuple(uses)).vars();
            let unresolved = vars.difference(&known).collect::<Vec<_>>();
            if unresolved.is_empty() {
                ready.push(param);
            } else {
                missing.insert(param.clone(), unresolved.len());
                for dep in unresolved {
                    reverse.entry(dep.clone()).or_default().push(param.clone());
                }
            }
        }
        while let Some(var) = ready.pop() {
            if known.insert(var.clone()) {
                for owner in reverse.remove(&var).unwrap_or_default() {
                    let count = missing.get_mut(&owner).unwrap();
                    *count -= 1;
                    if *count == 0 {
                        ready.push(owner);
                    }
                }
            }
        }
        known
    }
}
