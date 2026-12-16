//! Match positions across a whole inference group before replaying it.
//! Positional pairing only proposes a mapping. Full AST equality after
//! relocation still checks every pattern, name, literal and expansion origin.
use super::*;

#[derive(Default)]
pub(super) struct Positions(Map<usize, usize>);

impl Positions {
    pub(super) fn between(saved: &Map<String, Function>, w: &World) -> Result<Option<Self>> {
        let mut positions = Self::default();
        if saved
            .iter()
            .all(|(name, old)| w.functions.get(name) == Some(old))
        {
            return Ok(Some(positions));
        }
        for (name, old) in saved {
            let Some(current) = w.functions.get(name) else {
                return Ok(None);
            };
            let before = sites(old);
            let after = sites(current);
            if before.len() != after.len() {
                return Ok(None);
            }
            for (from, to) in before.into_iter().zip(after) {
                // Two nodes may originate at a single macro call site.
                // Recompute if a diagnostic would have ambiguous provenance.
                if positions
                    .0
                    .insert(from, to)
                    .is_some_and(|other| other != to)
                {
                    return Ok(None);
                }
            }
        }
        positions.0.retain(|from, to| *from != *to);
        for (name, old) in saved {
            let mut candidate = old.clone();
            positions.apply(&mut candidate)?;
            if candidate != w.functions[name] {
                return Ok(None);
            }
        }
        Ok(Some(positions))
    }

    pub(super) fn at(&self, old: usize) -> usize {
        self.0.get(&old).copied().unwrap_or(old)
    }

    pub(super) fn apply(&self, f: &mut Function) -> Result<()> {
        if self.0.is_empty() {
            return Ok(());
        }
        f.relocate(&|at| self.at(at))
    }
}

fn sites(function: &Function) -> Vec<usize> {
    let mut sites = vec![function.head.at];
    if let Body::Arms(arms) | Body::Macro(arms) = &function.body {
        let mut pending = arms
            .iter()
            .flat_map(|a| a.guard.iter().chain([&a.body]))
            .collect::<Vec<_>>();
        while let Some(e) = pending.pop() {
            sites.push(e.at);
            pending.extend(e.children());
        }
    }
    sites
}
