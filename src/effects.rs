//! A row consists of a sorted set of labels and independent open tails.
//! Within a function arrow, application of a label set to a variable
//! represents extension. No value-level type has a leading '!'.
use crate::{ast::*, solve::Solver, types::Ty};
use std::collections::BTreeSet;
mod application;
mod join;
mod union;
pub(crate) use application::Application;
pub(crate) use join::Join;

#[derive(Default)]
pub struct Effects {
    pub labels: BTreeSet<String>,
    pub tails: BTreeSet<Ty>,
}
impl Effects {
    pub fn add(&mut self, t: &Ty) {
        match t {
            // Quantified row names and rigid witnesses are tails, never
            // labels. Keep them intact through normalization and escape checks.
            Ty::Name(s)
                if crate::solve::generic(s)
                    || s.starts_with("#rigid")
                    || s.starts_with("#bound.") =>
            {
                self.tails.insert(t.clone());
            }
            Ty::Name(s) => self.labels.extend(
                s.trim_start_matches('!')
                    .split(',')
                    .filter(|x| !x.is_empty())
                    .map(str::to_owned),
            ),
            Ty::App(labels, tail) => {
                self.add(labels);
                self.add(tail)
            }
            Ty::Var(_) => {
                self.tails.insert(t.clone());
            }
            _ => {}
        }
    }
    pub fn term(&self) -> Ty {
        let fixed = Ty::name(format!(
            "!{}",
            self.labels.iter().cloned().collect::<Vec<_>>().join(",")
        ));
        if self.labels.is_empty() && self.tails.len() == 1 {
            return self.tails.first().unwrap().clone();
        }
        self.tails.iter().cloned().fold(fixed, Ty::app)
    }
    fn from_term(t: &Ty) -> Self {
        let mut row = Self::default();
        row.add(t);
        row
    }
    fn variable(&self) -> Option<&Ty> {
        self.tails
            .first()
            .filter(|t| self.tails.len() == 1 && matches!(t, Ty::Var(_)))
    }
    pub(crate) fn subset(&self, other: &Self) -> bool {
        self.labels.is_subset(&other.labels) && self.tails.is_subset(&other.tails)
    }
    fn difference(&self, other: &Self) -> Ty {
        Self {
            labels: self.labels.difference(&other.labels).cloned().collect(),
            tails: self.tails.difference(&other.tails).cloned().collect(),
        }
        .term()
    }
    pub fn infer(mut self, s: &mut Solver, expected: &Ty, at: usize, declared: bool) -> Result<()> {
        let target = s.resolve(expected);
        let allowed = Self::from_term(&target);
        if declared && self.subset(&allowed) {
            return Ok(());
        }
        if let Ty::Var(_) = target {
            // A recursive call contributes no new labels to its own fixed point.
            self.tails.remove(&target);
            return s.unify(expected, &self.term(), at);
        }
        if !self.labels.is_subset(&allowed.labels) {
            return Err(Error::new(
                "E304",
                at,
                format!("effects {:?} exceed {target}", self.labels),
            ));
        }
        for v in self.tails {
            s.unify(&v, allowed.tails.first().unwrap_or(&target), at)?
        }
        Ok(())
    }
}

impl Solver {
    /// Exact matching is still required when linking a specialized body
    /// with its signature. Remove common labels before solving row tails.
    pub(crate) fn unify_rows(&mut self, left: &Ty, right: &Ty, at: usize) -> Result<()> {
        let (left, right) = (self.resolve(left), self.resolve(right));
        if left == right {
            return Ok(());
        }
        let a = Effects::from_term(&left);
        let b = Effects::from_term(&right);
        if matches!(left, Ty::Var(_)) && !b.tails.contains(&left)
            || matches!(right, Ty::Var(_)) && !a.tails.contains(&right)
        {
            return self.unify(&left, &right, at);
        }
        match (a.variable(), b.variable()) {
            (Some(x), Some(y)) if a.labels == b.labels => return self.unify(x, y, at),
            (Some(x), Some(y)) => {
                // Both sides must supply the other's missing labels.
                // With the same variable, its lower bound is the symmetric
                // difference, not an infinite row containing itself.
                let residual = self.fresh();
                if x == y {
                    let mut row = Effects::from_term(&residual);
                    row.labels
                        .extend(a.labels.symmetric_difference(&b.labels).cloned());
                    return self.unify(x, &row.term(), at);
                }
                let extension = |left: &Effects, right: &Effects| {
                    Effects {
                        labels: left.labels.difference(&right.labels).cloned().collect(),
                        tails: BTreeSet::from([residual.clone()]),
                    }
                    .term()
                };
                self.unify(x, &extension(&b, &a), at)?;
                return self.unify(y, &extension(&a, &b), at);
            }
            (Some(x), None) if a.labels.is_subset(&b.labels) => {
                return self.unify(x, &b.difference(&a), at);
            }
            (None, Some(y)) if b.labels.is_subset(&a.labels) => {
                return self.unify(y, &a.difference(&b), at);
            }
            _ => {}
        }
        Err(Error::new(
            "E304",
            at,
            format!("incompatible effect rows {left} and {right}"),
        ))
    }
    /// Function arguments are contravariant, results covariant. At each
    /// arrow an implementation can use fewer effects than its caller allows.
    pub fn accept(&mut self, expected: &Ty, actual: &Ty, at: usize) -> Result<()> {
        let (expected, actual) = (self.resolve(expected), self.resolve(actual));
        if matches!(expected, Ty::Forall(..)) {
            let fixed = if matches!(actual, Ty::Forall(..)) {
                actual.vars()
            } else {
                BTreeSet::new()
            };
            return self.check_argument(&expected, &actual, fixed, at);
        }
        if let (Ty::Fn(x, e, r), Ty::Fn(y, d, s)) = (&expected, &actual) {
            self.accept(y, x, at)?;
            self.include_effects(e, d, at)?;
            self.accept(r, s, at)
        } else {
            self.unify(&expected, &actual, at)
        }
    }
    fn include_effects(&mut self, expected: &Ty, actual: &Ty, at: usize) -> Result<()> {
        let (expected, actual) = (self.resolve(expected), self.resolve(actual));
        if expected == actual {
            return Ok(());
        }
        let allowed = Effects::from_term(&expected);
        let supplied = Effects::from_term(&actual);
        if let Some(tail) = allowed.variable()
            && !supplied.tails.contains(tail)
        {
            return self.unify(tail, &supplied.difference(&allowed), at);
        }
        if supplied.subset(&allowed) {
            return Ok(());
        }
        if allowed.tails.len() > 1 {
            // Isolated checks of an unsaturated call must establish the
            // existence of an extension, not require a closed prefix.
            let flexible = allowed
                .tails
                .difference(&supplied.tails)
                .filter(|t| matches!(t, Ty::Var(_)))
                .cloned()
                .collect::<BTreeSet<_>>();
            if !flexible.is_empty() {
                for (tail, (row, _)) in union::bounds(vec![(supplied, allowed, at)], &flexible)? {
                    self.unify(&tail, &row.term(), at)?;
                }
                return Ok(());
            }
        }
        if matches!(actual, Ty::Var(_)) {
            return self.unify_rows(&actual, &expected, at);
        }
        if allowed.tails.is_empty()
            && supplied.labels.is_subset(&allowed.labels)
            && supplied.tails.iter().all(|t| matches!(t, Ty::Var(_)))
        {
            for tail in supplied.tails {
                self.unify(&tail, &Ty::pure(), at)?
            }
            return Ok(());
        }
        Err(Error::new(
            "E304",
            at,
            format!("effects {actual} exceed {expected}"),
        ))
    }
}

/// Verify a completed coercion without introducing new substitutions.
/// Only arrows admit effect subtyping, with contravariant inputs.
pub(crate) fn compatible(expected: &Ty, actual: &Ty) -> bool {
    if expected.quantified() || actual.quantified() {
        return aligned(&expected.canonical_binders(), &actual.canonical_binders());
    }
    aligned(expected, actual)
}

// Align all binders once. Restarting the numbering at each nested forall
// could identify a shadowed name with an enclosing binder.
fn aligned(expected: &Ty, actual: &Ty) -> bool {
    if expected == actual {
        return true;
    }
    match (expected, actual) {
        (Ty::Forall(a, x), Ty::Forall(b, y)) => a == b && aligned(x, y),
        (Ty::Fn(x, e, r), Ty::Fn(y, d, t)) => {
            aligned(y, x) && Effects::from_term(d).subset(&Effects::from_term(e)) && aligned(r, t)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinct_open_rows_get_the_missing_labels_and_a_shared_residual() {
        let mut s = Solver::default();
        let (a, b) = (s.fresh(), s.fresh());
        let x = Ty::name("!IO").app(a.clone());
        let y = Ty::name("!FFI").app(b.clone());
        s.unify_rows(&x, &y, 0).unwrap();
        assert_eq!(s.resolve(&x), s.resolve(&y));
        assert_eq!(s.resolve(&x).vars().len(), 1);
        s.unify_rows(&x, &Ty::name("!FFI,IO,State"), 0).unwrap();
        assert_eq!(s.resolve(&a), Ty::name("!FFI,State"));
        assert_eq!(s.resolve(&b), Ty::name("!IO,State"));
    }

    #[test]
    fn shared_tail_equations_are_idempotent_and_rigid_tails_cannot_be_extended() {
        let mut s = Solver::default();
        let tail = s.fresh();
        let left = Ty::name("!IO").app(tail.clone());
        s.unify_rows(&left, &tail, 0).unwrap();
        assert_eq!(s.resolve(&tail), s.resolve(&left));
        assert_eq!(s.resolve(&tail).vars().len(), 1);
        let rigid = Ty::name("#rigid1");
        let extended = Ty::name("!IO").app(rigid.clone());
        assert_eq!(s.unify_rows(&rigid, &extended, 0).unwrap_err().code, "E304");
    }
}
