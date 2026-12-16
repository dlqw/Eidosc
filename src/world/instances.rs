//! Enforce package ownership and termination on declarations, even if
//! the implementation is never called and its protocol has no methods.
use super::*;

impl World {
    pub(super) fn check_instance_owners(&self) -> Result<()> {
        for i in &self.instances {
            let owner = self.packages.owner(&i.module);
            let local = |header: &Header| {
                header.source.is_none() && self.packages.owner(&header.module) == owner
            };
            let proto = &self.protocols[&i.class];
            if !local(&proto.head)
                && !self
                    .data
                    .get(i.target.root())
                    .is_some_and(|d| local(&d.head))
            {
                return Err(Error::new(
                    "E401",
                    i.at,
                    format!(
                        "impl {}({}) must be declared in the package that owns the protocol or the outer type",
                        i.class, i.target
                    ),
                ));
            }
        }
        Ok(())
    }

    pub(super) fn check_instance_dependencies(&self) -> Result<()> {
        // Prerequisites are edges between compatible heads, not merely
        // between protocol names: P(B) requiring P(A) need not recurse.
        let mut edges = Map::<usize, BTreeSet<usize>>::new();
        let mut matches = Map::new();
        for (id, i) in self.instances.iter().enumerate() {
            for (index, (class, target)) in i.requires.iter().enumerate() {
                let targets = self
                    .instances
                    .iter()
                    .enumerate()
                    .filter_map(|(other, candidate)| {
                        (candidate.class == *class && overlap(&candidate.target, target))
                            .then_some(other)
                    })
                    .collect::<Vec<_>>();
                edges.entry(id).or_default().extend(targets.iter().copied());
                matches.insert((id, index), targets);
            }
        }
        let mut components = Map::new();
        for (index, group) in crate::components::cycles(&edges).into_iter().enumerate() {
            components.extend(group.into_iter().map(|id| (id, index)));
        }
        for (id, i) in self
            .instances
            .iter()
            .enumerate()
            .filter(|(_, i)| !i.requires.is_empty())
        {
            let head = Measure::of(&i.target);
            for (index, (class, target)) in i.requires.iter().enumerate() {
                let required = Measure::of(target);
                if let Some(var) = required
                    .parameters
                    .keys()
                    .find(|p| !head.parameters.contains_key(*p))
                {
                    return Err(Error::new(
                        "E303",
                        i.at,
                        format!(
                            "instance prerequisite {class}({target}) has unbound parameter {var}"
                        ),
                    ));
                }
                if let Some(component) = components.get(&id)
                    && matches[&(id, index)]
                        .iter()
                        .any(|other| components.get(other) == Some(component))
                    && !required.smaller_than(&head)
                {
                    return Err(Error::new(
                        "E303",
                        i.at,
                        format!(
                            "recursive prerequisite {class}({target}) must be structurally smaller than {}({})",
                            i.class, i.target
                        ),
                    ));
                }
            }
        }
        Ok(())
    }
}

// A smaller syntax tree alone is insufficient: duplicating a variable
// could make the prerequisite larger after substituting its actual type.
#[derive(Default)]
struct Measure {
    nodes: usize,
    parameters: Map<String, usize>,
}
impl Measure {
    fn of(t: &Ty) -> Self {
        let mut measure = Self::default();
        t.map_parameters(&mut |name| {
            *measure.parameters.entry(name.to_owned()).or_default() += 1;
            Ty::name(name)
        });
        t.transform(&mut |_| {
            measure.nodes += 1;
            None
        });
        measure
    }
    fn smaller_than(&self, other: &Self) -> bool {
        self.nodes < other.nodes
            && self
                .parameters
                .iter()
                .all(|(name, n)| other.parameters.get(name).is_some_and(|m| n <= m))
    }
}
