//! Compute the common interface of alternative function values. Callers
//! can supply only arguments accepted by every alternative, and must
//! account for every effect that any alternative may perform.
use super::*;

#[derive(Default)]
pub(crate) struct Join(Option<Ty>);

impl Join {
    pub fn push(
        &mut self,
        solver: &mut Solver,
        value: Ty,
        fixed: &BTreeSet<Ty>,
        at: usize,
    ) -> Result<()> {
        self.0 = Some(match &self.0 {
            None => value,
            Some(prev) => combine(solver, prev, &value, true, fixed, at)?,
        });
        Ok(())
    }

    pub fn finish(self, s: &mut Solver) -> Ty {
        self.0.unwrap_or_else(|| s.fresh())
    }
}

fn combine(
    s: &mut Solver,
    left: &Ty,
    right: &Ty,
    upper: bool,
    fixed: &BTreeSet<Ty>,
    at: usize,
) -> Result<Ty> {
    let (a, b) = (s.resolve(left), s.resolve(right));
    if a == b {
        return Ok(a);
    }
    if matches!((&a, &b), (Ty::Forall(..), Ty::Forall(..))) {
        if compatible(&a, &b) {
            return Ok(if upper { a } else { b });
        }
        if compatible(&b, &a) {
            return Ok(if upper { b } else { a });
        }
    }
    if let (Ty::Fn(x, e, r), Ty::Fn(y, d, t)) = (&a, &b) {
        let input = combine(s, x, y, !upper, fixed, at)?;
        let output = combine(s, r, t, upper, fixed, at)?;
        let mut row = Effects::from_term(&s.resolve(e));
        let other = Effects::from_term(&s.resolve(d));
        if upper {
            row.add(&other.term());
        } else {
            row = meet(s, row, other, fixed, at)?;
        }
        return Ok(input.arrow(row.term(), output));
    }
    s.unify(&a, &b, at)?;
    Ok(a)
}

// A fresh row on a polymorphic branch may be instantiated at the other
// branch's input. Intersecting variable names before doing this would
// make even two copies of the same polymorphic callback demand purity.
// Captured rows belong to the caller and cannot be instantiated here.
fn meet(
    s: &mut Solver,
    mut a: Effects,
    b: Effects,
    fixed: &BTreeSet<Ty>,
    at: usize,
) -> Result<Effects> {
    let flexible = |row: &Effects| row.variable().is_some_and(|v| !fixed.contains(v));
    match (flexible(&a), flexible(&b)) {
        (true, true) => {
            s.unify_rows(&a.term(), &b.term(), at)?;
            return Ok(Effects::from_term(&s.resolve(&a.term())));
        }
        (true, false) if a.tails.is_disjoint(&b.tails) => {
            s.unify(a.variable().unwrap(), &b.difference(&a), at)?;
            return Ok(b);
        }
        (false, true) if a.tails.is_disjoint(&b.tails) => {
            s.unify(b.variable().unwrap(), &a.difference(&b), at)?;
            return Ok(a);
        }
        _ => {}
    }
    a.labels.retain(|x| b.labels.contains(x));
    a.tails.retain(|x| b.tails.contains(x));
    Ok(a)
}
