//! Keep the receiver through local generalization. If a use later selects
//! a dynamic slot, packing has already checked that slot's prerequisites.
use super::*;

#[derive(Clone, PartialEq)]
pub(crate) struct Obligation {
    pub(super) bound: Bound,
    pub(super) source: Option<(usize, OriginTrace)>,
    slot: Option<Bound>,
}

impl From<Bound> for Obligation {
    fn from(bound: Bound) -> Self {
        Self {
            bound,
            slot: None,
            source: None,
        }
    }
}

impl Obligation {
    pub fn method(slot: &Bound, bound: Bound) -> Self {
        Self {
            bound,
            slot: Some(slot.clone()),
            source: None,
        }
    }

    pub fn map(&self, mut change: impl FnMut(&Ty) -> Ty) -> Self {
        let mut apply = |(name, t): &Bound| (name.clone(), change(t));
        Self {
            bound: apply(&self.bound),
            slot: self.slot.as_ref().map(apply),
            source: self.source.clone(),
        }
    }

    pub fn depends_on(&self, parameters: &Set<Ty>) -> bool {
        !self.bound.1.vars().is_disjoint(parameters)
            || self
                .slot
                .as_ref()
                .is_some_and(|(_, ty)| !ty.vars().is_disjoint(parameters))
    }
}

// Resolve plain constraints and each conditional set separately when an
// inferred function can forward a method to an existential dictionary.
// An independent use of the same constraint must remain unconditional.
#[derive(Default)]
pub(super) struct Requirements {
    pub all: Set<Bound>,
    sources: Map<Bound, (usize, OriginTrace)>,
    groups: Map<Option<Bound>, Set<Bound>>,
}

impl Requirements {
    pub fn collect(solver: &Solver, obligations: Vec<Obligation>) -> Self {
        let mut result = Self::default();
        for obligation in &obligations {
            if let Some(site) = &obligation.source {
                result
                    .sources
                    .entry(obligation.bound.clone())
                    .or_insert_with(|| site.clone());
            }
        }
        if obligations.iter().all(|o| o.slot.is_none()) {
            result.all.extend(obligations.into_iter().map(|o| o.bound));
            return result;
        }
        for obligation in obligations {
            let slot = match obligation.slot {
                Some((class, receiver)) => match solver.resolve(&receiver) {
                    ty @ Ty::Var(_) => Some((class, ty)),
                    ty if ty == Ty::name("dyn").app(Ty::name(&class)) => continue,
                    _ => None,
                },
                None => None,
            };
            result.all.insert(obligation.bound.clone());
            result
                .groups
                .entry(slot)
                .or_default()
                .insert(obligation.bound);
        }
        result
    }

    pub fn located(&self) -> impl Iterator<Item = Obligation> {
        self.all.iter().map(|bound| Obligation {
            bound: bound.clone(),
            slot: None,
            source: self.sources.get(bound).cloned(),
        })
    }
    pub fn evidence(&self, w: &World, ty: &Ty, at: usize) -> Result<Vec<Obligation>> {
        let mut out = vec![];
        if self.groups.keys().all(Option::is_none) {
            return Ok(out);
        }
        for (slot, terms) in &self.groups {
            let bounds = constraints::infer(
                w,
                ty,
                at,
                terms.iter().cloned().map(Obligation::from),
                vec![],
                false,
                None,
            )?;
            out.extend(bounds.into_iter().map(|bound| Obligation {
                bound,
                slot: slot.clone(),
                source: None,
            }));
        }
        Ok(out)
    }
}
