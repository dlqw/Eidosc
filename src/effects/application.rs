//! Collect arrow inclusions before choosing an effect for a polymorphic
//! call. The first pure callback must not close a row used by a later one.
use super::*;
use std::collections::BTreeMap;

#[derive(Clone, PartialEq)]
struct Inclusion {
    allowed: Ty,
    supplied: Ty,
    at: usize,
}
#[derive(Default, Clone, PartialEq)]
pub(crate) struct Application(Vec<Inclusion>);

impl Application {
    pub fn accept_scheme(
        &mut self,
        s: &mut Solver,
        expected: &Ty,
        actual: &Ty,
        fixed: BTreeSet<Ty>,
        at: usize,
    ) -> Result<()> {
        let mut deferred = Vec::new();
        s.check_scheme(
            expected,
            actual,
            fixed,
            at,
            |probe, required, supplied, at| {
                let mut inside = Self::default();
                inside.accept(probe, required, supplied, at)?;
                for edge in inside.0 {
                    let allowed = probe.resolve(&edge.allowed);
                    let supplied = probe.resolve(&edge.supplied);
                    // A row bound by this forall cannot be exported to the
                    // surrounding application. Free rows, on the other hand,
                    // must include the demands of all arguments together.
                    let rigid = |row: &Ty| {
                        Effects::from_term(row)
                            .tails
                            .iter()
                            .any(|t| !matches!(t, Ty::Var(_)))
                    };
                    if allowed.vars().is_empty() || rigid(&allowed) || rigid(&supplied) {
                        probe.include_effects(&allowed, &supplied, edge.at)?;
                    } else {
                        deferred.push(Inclusion {
                            allowed,
                            supplied,
                            at: edge.at,
                        });
                    }
                }
                Ok(())
            },
        )?;
        self.0.extend(deferred);
        Ok(())
    }

    pub fn accept(&mut self, s: &mut Solver, expected: &Ty, actual: &Ty, at: usize) -> Result<()> {
        let (expected, actual) = (s.resolve(expected), s.resolve(actual));
        if expected == actual {
            return Ok(());
        }
        match (&expected, &actual) {
            // The arguments of higher-order callbacks are compared in
            // reverse order below. At a nested binder we still need arrow
            // inclusion, not the equality used for invariant data fields.
            (Ty::Forall(..), Ty::Forall(..)) => {
                self.accept_scheme(s, &expected, &actual, actual.vars(), at)
            }
            (Ty::Fn(..), Ty::Var(_)) => {
                // An unannotated callback owns its own row. Equating it
                // with the caller's allowed row would force it to perform
                // effects contributed by other callbacks as well.
                let inferred = callback_type(s, &expected);
                s.unify(&actual, &inferred, at)?;
                self.accept(s, &expected, &inferred, at)
            }
            (Ty::Fn(x, e, r), Ty::Fn(y, d, t)) => {
                self.accept(s, y, x, at)?;
                if e != d {
                    self.0.push(Inclusion {
                        allowed: *e.clone(),
                        supplied: *d.clone(),
                        at,
                    });
                }
                self.accept(s, r, t, at)
            }
            _ => s.unify(&expected, &actual, at),
        }
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn describe(&self, names: &crate::solve::Subst) -> impl Iterator<Item = String> {
        let row = |t: &Ty| {
            format!(
                "{{{}}}",
                t.substitute(names).to_string().trim_start_matches('!')
            )
        };
        self.0
            .iter()
            .map(move |edge| format!("{} ⊆ {}", row(&edge.supplied), row(&edge.allowed)))
    }

    pub fn relocate(&mut self, mut position: impl FnMut(usize) -> usize) {
        for edge in &mut self.0 {
            edge.at = position(edge.at);
        }
    }

    pub fn instantiate(&self, s: &Solver, rename: &crate::solve::Subst) -> Self {
        Self(
            self.0
                .iter()
                .map(|edge| Inclusion {
                    allowed: s.resolve(&edge.allowed).substitute(rename),
                    supplied: s.resolve(&edge.supplied).substitute(rename),
                    at: edge.at,
                })
                .collect(),
        )
    }

    // Prefer solutions which impose no extra obligations on an inferred
    // callback parameter. A newly inferred input row may still have to
    // supply a label if every other destination has a stricter upper bound.
    pub fn preserve_inputs<'a>(
        &self,
        s: &Solver,
        current: &'a BTreeSet<Ty>,
        before: Option<&'a BTreeSet<Ty>>,
    ) -> &'a BTreeSet<Ty> {
        if let Some(previous) = before
            && previous != current
            && self.bounds(s, current).is_err()
        {
            previous
        } else {
            current
        }
    }

    // Delay a disjunction only when more arguments can still constrain
    // its destinations. Check consistency even for an unused prefix.
    pub fn finish(
        self,
        s: &mut Solver,
        remaining: &Ty,
        fixed: &BTreeSet<Ty>,
        pending: Option<&mut Self>,
    ) -> Result<()> {
        if let Some(output) = pending {
            let future = Ty::Tuple(s.resolve(remaining).split(usize::MAX).0).vars();
            if self.0.iter().any(|edge| {
                let allowed = Effects::from_term(&s.resolve(&edge.allowed));
                let actual = Effects::from_term(&s.resolve(&edge.supplied));
                !actual.subset(&allowed)
                    && allowed.tails.len() > 1
                    && allowed
                        .tails
                        .intersection(&future)
                        .any(|v| !fixed.contains(v))
            }) {
                self.bounds(s, fixed)?;
                output.0.extend(self.0);
                return Ok(());
            }
        }
        self.solve(s, remaining, fixed)
    }

    fn bounds(&self, s: &Solver, fixed: &BTreeSet<Ty>) -> Result<BTreeMap<Ty, (Effects, usize)>> {
        let mut constraints = vec![];
        let mut flexible = BTreeSet::new();
        let mut union = false;
        for edge in &self.0 {
            let allowed = Effects::from_term(&s.resolve(&edge.allowed));
            let supplied = Effects::from_term(&s.resolve(&edge.supplied));
            let candidates = allowed
                .tails
                .difference(fixed)
                .filter(|v| matches!(v, Ty::Var(_)) && !supplied.tails.contains(v));
            union |= allowed.tails.len() > 1 && candidates.clone().next().is_some();
            flexible.extend(candidates.cloned());
            constraints.push((supplied, allowed, edge.at));
        }
        if union {
            // A join can introduce fresh rows on the source side alone
            // (for example a pure alternative to a partial application).
            // These too have upper bounds. Only the surrounding scope's
            // input rows and rigid witnesses are independent constants.
            for (source, _, _) in &constraints {
                flexible.extend(
                    source
                        .tails
                        .difference(fixed)
                        .filter(|v| matches!(v, Ty::Var(_)))
                        .cloned(),
                );
            }
            return union::bounds(constraints, &flexible);
        }
        let mut bounds = BTreeMap::<Ty, (Effects, usize)>::new();
        for (supplied, allowed, at) in constraints {
            if let Some(tail) = allowed.variable()
                && flexible.contains(tail)
                && !supplied.tails.contains(tail)
            {
                let (lower, _) = bounds
                    .entry(tail.clone())
                    .or_insert_with(|| (Effects::default(), at));
                lower.add(&supplied.difference(&allowed));
            }
        }
        Ok(bounds)
    }

    pub fn solve(self, s: &mut Solver, remaining: &Ty, fixed: &BTreeSet<Ty>) -> Result<()> {
        if self.is_empty() {
            return Ok(());
        }
        let bounds = self.bounds(s, fixed)?;
        // A partially applied function retains a fresh residual row for
        // future callback arguments. The already supplied labels remain
        // mandatory. With no such arguments use the least solution.
        let future = Ty::Tuple(s.resolve(remaining).split(usize::MAX).0).vars();
        for (tail, (lower, at)) in bounds {
            let target = s.resolve(&tail);
            let mut row = Effects::from_term(&s.resolve(&lower.term()));
            if matches!(target, Ty::Var(_)) {
                row.tails.remove(&target);
                if future.contains(&target) {
                    if row.labels.is_empty() && row.tails.is_empty() {
                        continue;
                    }
                    row.tails.insert(s.fresh());
                }
                s.unify(&target, &row.term(), at)?;
            }
        }
        for edge in self.0 {
            let actual = s.resolve(&edge.supplied);
            let allowed = s.resolve(&edge.allowed);
            if !Effects::from_term(&actual).subset(&Effects::from_term(&allowed)) {
                s.include_effects(&allowed, &actual, edge.at)?;
            }
        }
        Ok(())
    }
}

fn callback_type(s: &mut Solver, ty: &Ty) -> Ty {
    if let Ty::Fn(x, e, r) = ty {
        let row = if e.vars().is_empty() {
            *e.clone()
        } else {
            s.fresh()
        };
        x.as_ref().clone().arrow(row, callback_type(s, r))
    } else {
        ty.clone()
    }
}
