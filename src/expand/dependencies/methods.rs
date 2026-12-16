//! Method bodies participate in scheduling just like ordinary helpers.
//! The instance headers are visible before inference. After inference the
//! selected method (or the set of possible dictionary entries) is known.
use super::*;
mod flow;

pub(in crate::expand) struct Sources<'a> {
    pub program: &'a Program,
    pub(super) methods: Vec<(String, &'a Function, &'a Instance)>,
}

impl<'a> Sources<'a> {
    pub fn new(program: &'a Program) -> Self {
        let methods = program
            .instances
            .iter()
            .enumerate()
            .flat_map(|(index, instance)| {
                instance
                    .methods
                    .iter()
                    .map(move |f| (format!("#{index}:{}", f.head.name), f, instance))
            })
            .collect();
        Self { program, methods }
    }
    fn method(&self, index: usize) -> Option<&(String, &'a Function, &'a Instance)> {
        self.methods
            .get(index.checked_sub(self.program.functions.len())?)
    }
    pub fn method_key(&self, index: usize) -> Option<&str> {
        self.method(index).map(|(name, ..)| name.as_str())
    }
    pub fn get(&self, index: usize) -> &'a Function {
        self.method(index)
            .map_or_else(|| &self.program.functions[index], |(_, f, _)| *f)
    }
    pub(super) fn label(&self, index: usize) -> String {
        let Some((_, f, instance)) = self.method(index) else {
            return self.get(index).head.path();
        };
        format!("{}({}).{}", instance.class, instance.target, f.head.name)
    }
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Target {
    Method(String),
    Helper(String),
    Pack(String),
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Use {
    target: Target,
    ty: Ty,
}

impl Use {
    fn pack(class: &str, ty: &Ty) -> Self {
        Self {
            target: Target::Pack(class.into()),
            ty: ty.clone(),
        }
    }

    fn with_type(&self, ty: Ty) -> Self {
        Self {
            target: self.target.clone(),
            ty,
        }
    }

    fn receiver(&self, concrete: &Ty) -> Option<Self> {
        let Ty::Fn(input, _, _) = &self.ty else {
            return None;
        };
        if input.root() != "dyn" {
            return None;
        }
        let mut call = self.clone();
        if let Ty::Fn(input, _, _) = &mut call.ty {
            **input = concrete.clone();
        }
        Some(call)
    }
}

impl Discovery {
    pub(in crate::expand) fn methods(&mut self, w: &World) -> Result<()> {
        let mut dispatch = Dispatch::default();
        for (name, sites) in flow::Flow::collect(w, &self.ids)? {
            let owner = self.ids[&name];
            let uses = local_instances(w, sites)?;
            dispatch
                .pending
                .extend(uses.iter().cloned().map(|site| (owner, site)));
            dispatch.bodies.insert(name, uses);
        }
        dispatch.resolve(w, self)
    }
}

// Substitute the arguments of one local use together, including through
// chains of aliases, before specializing any enclosing generic function.
fn local_instances(w: &World, mut pending: Vec<Use>) -> Result<Vec<Use>> {
    let mut seen = Set::new();
    let mut sites = Vec::new();
    while let Some(site) = pending.pop() {
        site.ty.check_instantiation("local dictionary", 0)?;
        if !seen.insert(site.clone()) {
            continue;
        }
        if let Some(uses) = &w.stage_uses
            && let Some(instances) = site.ty.vars().iter().find_map(|v| uses.get(v))
        {
            for binding in instances {
                let ty = w.solver.resolve(&site.ty.substitute(binding));
                pending.push(site.with_type(ty));
            }
        } else {
            sites.push(site);
        }
    }
    Ok(sites)
}

/// Carry each method signature through the use that supplied its type
/// arguments. A stage-wide product of all methods and selected instances
/// would introduce edges between unrelated dictionaries.
#[derive(Default)]
struct Dispatch {
    bodies: BTreeMap<String, Vec<Use>>,
    pending: Vec<(usize, Use)>,
    packages: BTreeMap<String, Set<(usize, Ty)>>,
    dynamic: BTreeMap<String, Set<Use>>,
}

impl Dispatch {
    fn resolve(&mut self, w: &World, discovery: &mut Discovery) -> Result<()> {
        let mut seen = Set::new();
        while let Some((owner, site)) = self.pending.pop() {
            site.ty.check_instantiation("compile-time dictionary", 0)?;
            if !seen.insert((owner, site.clone())) {
                continue;
            }
            match &site.target {
                Target::Pack(class) => self.package(owner, class, &site.ty),
                Target::Helper(name) => self.follow(w, owner, name, &site.ty)?,
                Target::Method(name) => {
                    if let Some(key) = w.method(name, &site.ty) {
                        if let Some(&id) = discovery.ids.get(&key) {
                            discovery.graph.calls.entry(owner).or_default().insert(id);
                            self.follow(w, owner, &key, &site.ty)?;
                        }
                    } else if matches!(&site.ty, Ty::Fn(input,_,_) if input.root()=="dyn") {
                        self.dynamic_call(&w.names[name].bounds[0].0, site);
                    }
                }
            }
        }
        Ok(())
    }

    fn follow(&mut self, w: &World, owner: usize, key: &str, signature: &Ty) -> Result<()> {
        let Some(body) = self.bodies.get(key) else {
            return Ok(());
        };
        let symbol = &w.names[key];
        if symbol.bounds.is_empty() || symbol.ty == *signature {
            return Ok(());
        }
        let mut solver = w.solver.isolated();
        let rename = symbol
            .ty
            .vars()
            .into_iter()
            .map(|v| (v, solver.fresh()))
            .collect();
        let fresh = symbol.ty.substitute(&rename);
        solver.unify(&fresh, signature, w.functions[key].head.at)?;
        for site in body {
            let ty = solver.resolve(&site.ty.substitute(&rename));
            if ty != site.ty {
                self.pending.push((owner, site.with_type(ty)));
            }
        }
        Ok(())
    }

    fn package(&mut self, owner: usize, class: &str, ty: &Ty) {
        if self
            .packages
            .entry(class.into())
            .or_default()
            .insert((owner, ty.clone()))
        {
            for site in self.dynamic.get(class).into_iter().flatten() {
                if let Some(call) = site.receiver(ty) {
                    self.pending.push((owner, call));
                }
            }
        }
    }

    fn dynamic_call(&mut self, class: &str, site: Use) {
        if self
            .dynamic
            .entry(class.into())
            .or_default()
            .insert(site.clone())
        {
            for (owner, ty) in self.packages.get(class).into_iter().flatten() {
                if let Some(call) = site.receiver(ty) {
                    self.pending.push((*owner, call));
                }
            }
        }
    }
}
