//! Reuse the checked macro environment and the result of declaration macros.
//! Value expressions and typed macro arguments are always expanded afresh.
use super::{stage::Stage, *};
use std::sync::Arc;

#[derive(Clone, Default)]
pub(crate) struct Cache {
    snapshot: Option<Arc<Snapshot>>,
    pub hit: bool,
    pub derivations: usize,
}

struct Snapshot {
    inputs: Inputs,
    // Captured after all declaration macros, before the first expression.
    // Cloning restores both the hygiene counter and the consumed node budget.
    expander: Expander,
    instances: Vec<Instance>,
    functions: Vec<Function>,
    derivations: usize,
}

struct Inputs {
    packages: Arc<PackageScope>,
    data: Vec<Data>,
    protocols: Vec<Protocol>,
    instances: Vec<Instance>,
    methods: std::collections::BTreeSet<usize>,
    resources: ResourcesByFile,
    macros: Vec<Function>,
    helpers: BTreeMap<usize, Function>,
    globals: Vec<String>,
}

fn definitions(p: &Program) -> impl Iterator<Item = &Function> {
    p.functions
        .iter()
        .filter(|f| matches!(f.body, Body::Macro(_)))
}

impl Inputs {
    fn capture(p: &Program, plan: &Dependencies) -> Self {
        Self {
            packages: p.packages.clone(),
            data: p.data.clone(),
            protocols: p.protocols.clone(),
            instances: p.instances.clone(),
            methods: plan
                .layers
                .iter()
                .flatten()
                .filter_map(|i| i.checked_sub(p.functions.len()))
                .collect(),
            resources: p.resources.clone(),
            macros: definitions(p).cloned().collect(),
            helpers: plan
                .helpers
                .iter()
                .map(|&i| (i, p.functions[i].clone()))
                .collect(),
            globals: p.functions.iter().map(|f| f.head.path()).collect(),
        }
    }
    // All headers affect instance selection, but only bodies selected by
    // the last successful stage can change its generated code.
    fn matches_instances(&self, current: &[Instance]) -> bool {
        let mut offset = 0;
        self.instances.len() == current.len()
            && self.instances.iter().zip(current).all(|(old, new)| {
                let start = offset;
                offset += old.methods.len();
                old.module == new.module
                    && old.at == new.at
                    && old.class == new.class
                    && old.target == new.target
                    && old.requires == new.requires
                    && old.methods.len() == new.methods.len()
                    && old
                        .methods
                        .iter()
                        .zip(&new.methods)
                        .enumerate()
                        .all(|(i, (a, b))| {
                            a.head == b.head
                                && a.sig == b.sig
                                && a.requires == b.requires
                                && (!self.methods.contains(&(start + i)) || a.body == b.body)
                        })
            })
    }
    fn matches(&self, p: &Program) -> bool {
        self.packages == p.packages
            && self.resources == p.resources
            && self.data == p.data
            && self.protocols == p.protocols
            && self.matches_instances(&p.instances)
            && self.macros.iter().eq(definitions(p))
            && self
                .helpers
                .iter()
                .all(|(&i, f)| p.functions.get(i) == Some(f))
            && self.globals.len() == p.functions.len()
            && self
                .globals
                .iter()
                .zip(&p.functions)
                .all(|(path, f)| path.strip_prefix(&f.head.module) == Some(f.head.name.as_str()))
    }
}

pub(super) fn prepare(
    p: &mut Program,
    declarations: &World,
    mut cache: Option<&mut Cache>,
) -> Result<Expander> {
    if let Some(cache) = cache.as_deref_mut() {
        cache.hit = false;
        cache.derivations = 0;
    }
    if !Stage::required(p) {
        return Expander::new(p, declarations, Stage::default());
    }
    if let Some(cache) = cache.as_deref_mut()
        && let Some(snapshot) = &cache.snapshot
        && snapshot.inputs.matches(p)
    {
        cache.hit = true;
        cache.derivations = snapshot.derivations;
        p.functions.extend_from_slice(&snapshot.functions);
        p.instances.extend_from_slice(&snapshot.instances);
        return Ok(snapshot.expander.clone());
    }
    let (mut expander, plan) = Expander::compile(p, declarations)?;
    let inputs = cache.as_ref().map(|_| Inputs::capture(p, &plan));
    let start = p.instances.len();
    let functions = p.functions.len();
    let mut derivations = 0;
    for d in declarations.data.values() {
        if let Some(attrs) = d.head.attrs.get("derive") {
            for name in attrs {
                match expander.derive(declarations, d, name)? {
                    declaration::Generated::Methods(instance) => p.instances.push(instance),
                    declaration::Generated::Functions(items) => p.functions.extend(items),
                }
                derivations += 1;
            }
        }
    }
    if let (Some(cache), Some(inputs)) = (cache, inputs) {
        cache.snapshot = Some(Arc::new(Snapshot {
            inputs,
            expander: expander.clone(),
            instances: p.instances[start..].to_vec(),
            functions: p.functions[functions..].to_vec(),
            derivations,
        }));
    }
    Ok(expander)
}
