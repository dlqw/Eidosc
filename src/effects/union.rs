//! Solve simultaneous inclusions between unions of rows. For each label
//! (or rigid tail) separately, a constraint is an implication between two
//! disjunctions. A variable cannot supply that label if it flows into a
//! row with no possible destination for it. Propagate those exclusions
//! before satisfying demands, so the order of the arguments is immaterial.
use super::*;
use std::collections::BTreeMap;

type Set = BTreeSet<Ty>;

struct Row {
    known: Set,
    variables: Set,
}

impl Row {
    fn new(row: Effects, flexible: &Set) -> Self {
        let (variables, mut known): (Set, Set) =
            row.tails.into_iter().partition(|x| flexible.contains(x));
        known.extend(row.labels.into_iter().map(|x| Ty::name(format!("!{x}"))));
        Self { known, variables }
    }

    fn contains(&self, atom: &Ty, chosen: &Set) -> bool {
        self.known.contains(atom) || !self.variables.is_disjoint(chosen)
    }
}

struct Rule {
    source: Row,
    target: Row,
    at: usize,
}

fn solve_atom(rules: &[Rule], flexible: &Set, atom: &Ty) -> Result<Set> {
    let mut possible = flexible.clone();
    loop {
        let previous = possible.len();
        for rule in rules {
            if !rule.target.contains(atom, &possible) {
                if rule.source.known.contains(atom) {
                    return Err(Error::new(
                        "E304",
                        rule.at,
                        format!("effect {atom} exceeds the allowed rows"),
                    ));
                }
                possible.retain(|x| !rule.source.variables.contains(x));
            }
        }
        if possible.len() == previous {
            break;
        }
    }

    // Satisfy forced destinations first. When an atom is required only by
    // an unresolved union, keep its symmetric alternatives equivalent.
    let mut chosen = Set::new();
    loop {
        let mut required = Set::new();
        let mut alternatives = Set::new();
        for rule in rules {
            if !rule.source.contains(atom, &chosen) || rule.target.contains(atom, &chosen) {
                continue;
            }
            let mut candidates = rule.target.variables.intersection(&possible);
            if let Some(first) = candidates.next() {
                if let Some(second) = candidates.next() {
                    alternatives.insert(first.clone());
                    alternatives.insert(second.clone());
                    alternatives.extend(candidates.cloned());
                } else {
                    required.insert(first.clone());
                }
            }
        }
        if !required.is_empty() {
            chosen.extend(required);
        } else if !alternatives.is_empty() {
            chosen.extend(alternatives);
        } else {
            return Ok(chosen);
        }
    }
}

pub(super) fn bounds(
    constraints: Vec<(Effects, Effects, usize)>,
    flexible: &Set,
) -> Result<BTreeMap<Ty, (Effects, usize)>> {
    let mut atoms = Set::new();
    let mut solutions = BTreeMap::new();
    let mut rules = Vec::new();
    for (a, b, at) in constraints {
        let source = Row::new(a, flexible);
        let target = Row::new(b, flexible);
        atoms.extend(source.known.iter().cloned());
        for v in source.variables.union(&target.variables) {
            solutions
                .entry(v.clone())
                .or_insert_with(|| (Effects::default(), at));
        }
        rules.push(Rule { source, target, at });
    }
    for atom in atoms {
        for v in solve_atom(&rules, flexible, &atom)? {
            solutions.get_mut(&v).unwrap().0.add(&atom);
        }
    }
    Ok(solutions)
}

impl Solver {
    pub(crate) fn unify_unions(&mut self, pairs: Vec<(Ty, Ty)>, at: usize) -> Result<()> {
        if pairs.is_empty() {
            return Ok(());
        }
        let mut constraints = vec![];
        let mut flexible = Set::new();
        let mut fixed = Set::new();
        for (a, b) in &pairs {
            let (a, b) = (self.resolve(a), self.resolve(b));
            if a == b {
                continue;
            }
            // Match a generic signature against the requested instance.
            // Unknowns of the requested type remain independent witnesses.
            let (pattern, instance) = if a.vars().is_empty() { (b, a) } else { (a, b) };
            flexible.extend(pattern.vars());
            fixed.extend(instance.vars());
            for (source, target) in [(&pattern, &instance), (&instance, &pattern)] {
                constraints.push((Effects::from_term(source), Effects::from_term(target), at));
            }
        }
        flexible.retain(|v| !fixed.contains(v));
        for (tail, (value, _)) in bounds(constraints, &flexible)? {
            self.unify(&tail, &value.term(), at)?;
        }
        for (a, b) in pairs {
            self.unify_rows(&a, &b, at)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A row is a subset of {a, b, IO}. For every pair of inclusions,
    // compare the solver with exhaustive assignments of IO to a and b.
    #[test]
    fn disjunctive_inclusions_match_the_truth_table() {
        let atom = Ty::name("!IO");
        let flexible = Set::from([Ty::Var(0), Ty::Var(1)]);
        let row = |bits: u32| Row {
            known: if bits & 4 != 0 {
                Set::from([atom.clone()])
            } else {
                Set::new()
            },
            variables: (0..2)
                .filter(|i| bits & (1 << i) != 0)
                .map(Ty::Var)
                .collect(),
        };
        for code in 0..4096u32 {
            let rules = [0, 6].map(|shift| Rule {
                source: row(code >> shift & 7),
                target: row(code >> (shift + 3) & 7),
                at: 0,
            });
            let valid = |bits: u32| {
                let assignment = bits | 4;
                [0, 6].iter().all(|shift| {
                    let test = code >> shift;
                    test & assignment == 0 || (test >> 3) & assignment != 0
                })
            };
            let result = solve_atom(&rules, &flexible, &atom);
            assert_eq!(result.is_ok(), (0..4).any(valid), "{code}");
            if let Ok(chosen) = result {
                let bits = (0..2)
                    .filter(|i| chosen.contains(&Ty::Var(*i)))
                    .fold(0, |bits, i| bits | 1 << i);
                assert!(valid(bits), "{code}: {bits}");
            }
        }
    }
}
