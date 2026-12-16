//! Changes to the namespace can alter lookup even for an unedited name.
//! Changes to an existing protocol affect only consumers of that protocol.
use super::*;

#[derive(PartialEq)]
struct Interface {
    declaration: Protocol,
    instances: Vec<(Ty, Vec<Bound>)>,
}

#[derive(Default)]
pub(super) struct Changes {
    protocols: Set<String>,
    spellings: Set<String>,
}

impl Changes {
    pub(super) fn affects(&self, trace: &Trace) -> bool {
        !self.protocols.is_disjoint(&trace.protocols)
            || !self.spellings.is_disjoint(&trace.spellings)
    }
}

// A new binding anywhere along a qualified lookup path has the same
// terminal identifier. Retain it even for names resolved to locals.
pub(super) fn spelling(name: &str) -> &str {
    name.rsplit(['.', ':']).next().unwrap()
}

pub(super) struct Environment {
    packages: Arc<PackageScope>,
    names: Map<String, Symbol>,
    methods: Set<String>,
    pub(super) functions: Set<String>,
    data: Map<String, Data>,
    protocols: Map<String, Interface>,
    kinds: Map<String, crate::kind::Kind>,
}

impl Environment {
    pub(super) fn capture(w: &World) -> Self {
        // Inference depends on declarations, not their byte positions.
        let mut data = w.data.clone();
        for item in data.values_mut() {
            item.head.at = 0;
            item.field_positions.clear();
        }
        let mut protocols = w
            .protocols
            .clone()
            .into_iter()
            .map(|(name, mut declaration)| {
                declaration.head.at = 0;
                (
                    name,
                    Interface {
                        declaration,
                        instances: vec![],
                    },
                )
            })
            .collect::<Map<_, _>>();
        for instance in &w.instances {
            protocols
                .get_mut(&instance.class)
                .unwrap()
                .instances
                .push((instance.target.clone(), instance.requires.clone()));
        }
        let (methods, names): (Map<_, _>, Map<_, _>) = w
            .names
            .clone()
            .into_iter()
            .partition(|(_, symbol)| matches!(symbol.origin, Origin::Method));
        Self {
            packages: w.packages.clone(),
            names,
            methods: methods.into_keys().collect(),
            functions: w.functions.keys().cloned().collect(),
            data,
            protocols,
            kinds: w.kinds.clone(),
        }
    }

    pub(super) fn changed(&self, prior: &Self) -> Option<Changes> {
        if self.packages != prior.packages
            || self.data != prior.data
            || self.kinds != prior.kinds
            || self.names.len() != prior.names.len()
            || self.protocols.len() != prior.protocols.len()
        {
            return None;
        }
        for (key, symbol) in &self.names {
            let old = prior.names.get(key)?;
            if !same_scheme(symbol, old) {
                return None;
            }
        }
        let mut changed = Changes::default();
        for key in self
            .methods
            .symmetric_difference(&prior.methods)
            .chain(self.functions.symmetric_difference(&prior.functions))
        {
            changed.spellings.insert(spelling(key).to_owned());
        }
        for (key, current) in &self.protocols {
            let old = prior.protocols.get(key)?;
            if current.declaration.kind != old.declaration.kind
                || current.declaration.head != old.declaration.head
            {
                return None;
            }
            if current != old {
                changed.protocols.insert(key.clone());
            }
        }
        Some(changed)
    }
}
