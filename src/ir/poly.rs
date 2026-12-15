//! Quantified functions travel as tuples of concrete unary adapters.
//! A frame is a particular specialization of a body. A demand flows
//! backwards from an instantiation through argument and capture bindings.
use super::*;
use crate::representation::LayoutContext;
use crate::solve::Solver;
mod calls;
mod constructors;
mod data;

struct Context<'a> {
    world: &'a LayoutContext<'a>,
    module: &'a Module,
    indirect: &'a Indirect,
}

fn unsupported(at: usize, why: &str) -> Error {
    Error::new("E620", at, why)
}

/// All first-class consumers of the same quantified argument must be
/// callable through one ABI. Alpha-renaming does not change that ABI.
#[derive(Default, Clone, PartialEq)]
pub(crate) struct Indirect {
    tables: std::sync::Arc<Map<Ty, Vec<Ty>>>,
    open: bool,
}
impl Indirect {
    // Inferred parameters can be freshened by generalizing the product
    // containing this field. Number them by first occurrence, preserving
    // equality between repeated parameters and separate forall scopes.
    fn key(scheme: &Ty) -> Ty {
        // Arrow effects constrain calls, but are not part of the calling
        // convention. A consumer passed contravariantly and its caller
        // must agree on the number and order of table entries.
        let mut free = Map::new();
        Self::arrows(scheme, scheme, false)
            .canonical_binders()
            .transform(&mut |ty| {
                if let Ty::Var(id) = ty {
                    let next = free.len() as u32;
                    Some(Ty::Var(*free.entry(*id).or_insert(next)))
                } else {
                    None
                }
            })
    }

    pub fn has_open_schemes(&self) -> bool {
        self.open
    }

    // Change only arrows present in the scheme, never a function supplied
    // as a type argument. Retain variable rows and their instantiations.
    fn arrows(pattern: &Ty, ty: &Ty, restore: bool) -> Ty {
        match (pattern, ty) {
            (Ty::Fn(x, row, z), Ty::Fn(a, effect, b)) => {
                let term = if matches!(&**row, Ty::Name(n) if n.starts_with('!') && !crate::solve::generic(n))
                {
                    if restore { *row.clone() } else { Ty::pure() }
                } else {
                    *effect.clone()
                };
                Self::arrows(x, a, restore).arrow(term, Self::arrows(z, b, restore))
            }
            (Ty::Forall(_, p), Ty::Forall(names, body)) => {
                Ty::Forall(names.clone(), Box::new(Self::arrows(p, body, restore)))
            }
            _ => ty.clone(),
        }
    }
    pub fn slots(&self, quantified: &Ty) -> Vec<Ty> {
        let Ty::Forall(_, pattern) = quantified else {
            return vec![];
        };
        self.tables
            .get(&Self::key(quantified))
            .into_iter()
            .flatten()
            .map(|ty| Self::arrows(pattern, ty, true))
            .collect()
    }
    /// A quantified data field has a printable value even if no projection
    /// instantiates it. Pick a closed representation using the entry rules.
    /// Function fields can be displayed without building any closures.
    pub fn display_witness(&self, w: &World, scheme: &Ty, at: usize) -> Result<Option<Ty>> {
        let Ty::Forall(_, body) = scheme else {
            return Ok(None);
        };
        if matches!(**body, Ty::Fn(..)) || !self.slots(scheme).is_empty() {
            return Ok(None);
        }
        let ty = w.solver.isolated().named(body, &mut Map::new());
        let mut subst = Map::new();
        w.witnesses(&ty, &Set::new(), &mut subst, at)?;
        Ok(Some(ty.substitute(&subst)))
    }
    pub fn require(&mut self, quantified: &Ty, entries: &[Ty], at: usize) -> Result<()> {
        if entries.is_empty() {
            return Ok(());
        }
        let key = Self::key(quantified);
        let Ty::Forall(_, pattern) = quantified else {
            return Err(unsupported(at, "expected an indirect quantified argument"));
        };
        let entries = entries
            .iter()
            .map(|ty| Self::arrows(pattern, ty, false))
            .collect::<Vec<_>>();
        if self
            .tables
            .get(&key)
            .is_some_and(|xs| entries.iter().all(|t| xs.binary_search(t).is_ok()))
        {
            return Ok(());
        }
        self.open |= !key.vars().is_empty();
        let target = std::sync::Arc::make_mut(&mut self.tables)
            .entry(key)
            .or_default();
        for t in &entries {
            t.check_instantiation("indirect quantified argument", at)?;
            if !t.vars().is_empty() {
                return Err(unsupported(
                    at,
                    "open type in an indirect quantified argument",
                ));
            }
            if let Err(index) = target.binary_search(t) {
                target.insert(index, t.clone());
            }
        }
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct Adapters {
    pub layouts: Map<Ty, Vec<Ty>>,
    pub slots: Slots,
    pub inputs: Inputs,
}

type Node = (usize, Reg);
type Uses = Map<Node, Set<Ty>>;
type Slots = Map<Reg, Vec<Ty>>;
type Input = (Reg, usize, Option<Ty>);
type Inputs = Map<Input, Vec<Ty>>;

#[derive(Default)]
struct Pending<'a> {
    instances: Vec<(Node, Node)>,
    calls: Vec<(&'a Instruction, &'a Callee)>,
}

struct Frame<'a> {
    module: &'a Module,
    body: &'a FunctionIr,
    solver: Solver,
    // Equal open arrows denote the same representation inside this
    // specialization, including occurrences behind a projection or phi.
    layouts: Map<Ty, Node>,
}
#[derive(Default)]
struct Demands<'a> {
    frames: Map<calls::Key, usize>,
    jobs: Vec<Frame<'a>>,
    inherited: Map<Ty, Vec<Ty>>,
    edges: Map<Node, Set<Node>>,
    uses: Uses,
    inputs: Map<Input, Node>,
    indirect: Inputs,
    packages: Vec<(Node, Ty)>,
    projections: Vec<(Node, Ty)>,
    closures: Vec<(usize, &'a Instruction)>,
}

impl<'a> Demands<'a> {
    fn link(&mut self, source: Node, target: Node) {
        self.uses.entry(source).or_default();
        self.uses.entry(target).or_default();
        self.edges.entry(target).or_default().insert(source);
    }
    /// Recompute projection demands without invalidating the node IDs
    /// allocated for fields discovered during the previous iteration.
    fn restore(&mut self, mut seeds: Uses) -> Uses {
        if seeds.len() < self.uses.len() {
            for &node in self.uses.keys() {
                seeds.entry(node).or_default();
            }
        }
        std::mem::replace(&mut self.uses, seeds)
    }

    fn propagate(&mut self) {
        let mut pending = self
            .uses
            .iter()
            .filter_map(|(&k, v)| (!v.is_empty()).then_some(k))
            .collect::<Vec<_>>();
        while let Some(key) = pending.pop() {
            let types = self.uses[&key].clone();
            for &prev in self.edges.get(&key).into_iter().flatten() {
                let target = self.uses.entry(prev).or_default();
                let old = target.len();
                target.extend(types.iter().cloned());
                if target.len() != old {
                    pending.push(prev)
                }
            }
        }
    }

    fn aliases(&mut self, frame: usize) {
        let f = &self.jobs[frame];
        let mut layouts = f.layouts.clone();
        let mut aliases = Vec::new();
        for (r, t) in f.body.types.iter().enumerate() {
            if !matches!(t, Ty::Fn(..) | Ty::Var(_)) {
                continue;
            }
            let t = f.solver.resolve(t);
            if !matches!(t, Ty::Fn(..)) || t.vars().is_empty() {
                continue;
            }
            let node = (frame, r);
            if self.uses.contains_key(&node) {
                layouts.entry(t.clone()).or_insert(node);
            }
            aliases.push((node, t));
        }
        for (node, ty) in aliases {
            if let Some(&other) = layouts.get(&ty)
                && node != other
            {
                self.link(node, other);
                self.link(other, node);
            }
        }
        self.jobs[frame].layouts = layouts;
    }

    fn indirect_input(
        &mut self,
        b: &Context<'_>,
        frame: usize,
        i: &Instruction,
        index: usize,
        ty: &Ty,
    ) {
        if !matches!(ty, Ty::Forall(..)) {
            return;
        }
        let slots = b.indirect.slots(ty);
        self.uses
            .entry((frame, i.args[index].reg()))
            .or_default()
            .extend(slots.iter().cloned());
        if frame == 0 {
            self.indirect.insert((i.dst, index, None), slots);
        }
    }

    fn seed(&mut self, w: &LayoutContext<'_>, frame: usize) -> Result<()> {
        let body = self.jobs[frame].body;
        for &r in &body.schemes {
            let ty = self.jobs[frame].solver.resolve(&body.types[r]);
            if matches!(ty, Ty::Fn(..) | Ty::Forall(..)) {
                self.uses.entry((frame, r)).or_default();
            } else {
                self.open_fields(w, frame, &ty)?;
            }
        }
        for &r in &body.blocks[0].params {
            if matches!(body.types[r], Ty::Forall(..)) {
                self.uses.entry((frame, r)).or_default();
            }
        }
        Ok(())
    }

    fn scan(&mut self, b: &Context<'a>, frame: usize) -> Result<Pending<'a>> {
        let body = self.jobs[frame].body;
        let mut todo = Pending::default();
        for i in body.blocks.iter().flat_map(|block| &block.code) {
            if i.unused {
                let t = self.jobs[frame].solver.resolve(&body.types[i.dst]);
                if matches!(t, Ty::Fn(..)) && !t.vars().is_empty() {
                    self.uses.entry((frame, i.dst)).or_default();
                }
            }
            if i.publishes_scheme(body) {
                let scheme = self.jobs[frame].solver.resolve(&body.types[i.dst]);
                self.uses
                    .entry((frame, i.dst))
                    .or_default()
                    .extend(b.indirect.slots(&scheme));
            }
            match &i.op {
                Op::Construct { .. } | Op::Tuple
                    if i.has_quantified_fields(b.world, &body.types[i.dst]) =>
                {
                    let owner = self.jobs[frame].solver.resolve(&body.types[i.dst]);
                    for (index, field) in i.quantified_fields(b.world, &owner)? {
                        self.indirect_input(b, frame, i, index, &field);
                    }
                }
                Op::Widen => {
                    self.interface(frame, &body.types[i.args[0].reg()], &body.types[i.dst])
                }
                Op::Quantify => {
                    let node = (frame, i.dst);
                    let ty = self.jobs[frame]
                        .solver
                        .resolve(&body.types[i.args[0].reg()]);
                    self.uses.entry(node).or_default();
                    if matches!(ty, Ty::Fn(..) | Ty::Forall(..)) {
                        self.link((frame, i.args[0].reg()), node);
                    } else {
                        self.open_fields(b.world, frame, &ty)?;
                        self.packages.push((node, ty));
                    }
                }
                Op::Instantiate => {
                    let source = (frame, i.args[0].reg());
                    let solver = &self.jobs[frame].solver;
                    let from = solver.resolve(&body.types[source.1]);
                    if !matches!(from, Ty::Fn(..) | Ty::Forall(..)) {
                        let to = solver.resolve(&body.types[i.dst]);
                        self.specialize_fields(b.world, frame, &from, &to)?;
                        continue;
                    }
                    self.uses.entry(source).or_default();
                    todo.instances.push((source, (frame, i.dst)));
                }
                Op::Apply => {
                    let ty = self.jobs[frame]
                        .solver
                        .resolve(&body.types[i.args[0].reg()]);
                    if let Ty::Fn(input, _, _) = ty {
                        self.indirect_input(b, frame, i, 1, &input);
                    }
                }
                Op::Partial(c) => {
                    let params = c.signature.split(i.args.len()).0;
                    for (index, t) in params.iter().enumerate() {
                        if matches!(t, Ty::Forall(..)) {
                            let t = self.jobs[frame].solver.resolve(t);
                            self.indirect_input(b, frame, i, index, &t);
                        }
                    }
                }
                Op::Direct(c) => todo.calls.push((i, c)),
                Op::Closure(_)
                    if i.args.iter().any(|v| {
                        body.schemes.contains(&v.reg())
                            || matches!(body.types[v.reg()], Ty::Forall(..))
                    }) =>
                {
                    self.closures.push((frame, i));
                }
                _ => {}
            }
        }
        Ok(todo)
    }

    fn visit(&mut self, b: &Context<'a>, frame: usize) -> Result<()> {
        self.seed(b.world, frame)?;
        let Pending { calls, instances } = self.scan(b, frame)?;
        self.aliases(frame);
        // Register all uses before visiting producers, so a returned
        // closure can flow directly into a higher-rank parameter.
        for (i, c) in calls.into_iter().rev() {
            if !self.uses.contains_key(&(frame, i.dst))
                && !c
                    .signature
                    .split(i.args.len())
                    .0
                    .iter()
                    .any(|p| matches!(p, Ty::Forall(..)))
            {
                continue;
            }
            let sig = self.jobs[frame].solver.resolve(&c.signature);
            let params = sig.split(i.args.len()).0;
            // The interface name has no code. Follow the same instance
            // that will consume the caller's quantified argument.
            if let Some(target) = c.specialized_target(b.world, &sig) {
                self.bind(b, frame, i, &target, sig, params)?;
            }
        }
        self.aliases(frame);
        let body = self.jobs[frame].body;
        for (source, dst) in instances {
            if self.uses.contains_key(&dst) {
                self.link(source, dst);
            } else {
                let ty = self.jobs[frame].solver.resolve(&body.types[dst.1]);
                if !ty.vars().is_empty() {
                    if !matches!(ty, Ty::Fn(..)) {
                        self.open_fields(b.world, frame, &ty)?;
                    }
                    self.projections.push((source, ty));
                } else {
                    self.uses.entry(source).or_default().insert(ty);
                }
            }
        }
        Ok(())
    }

    // A closure can itself be generalized. Discover its concrete calls first,
    // then ask each specialized body which of the captured adapters it uses.
    fn collect(&mut self, b: &Context<'a>, root: &'a FunctionIr, context: &Solver) -> Result<()> {
        self.jobs.push(Frame {
            module: b.module,
            body: root,
            solver: context.clone(),
            layouts: Map::new(),
        });
        for (ty, slots) in std::mem::take(&mut self.inherited) {
            let node = self.field_node(0, &ty);
            self.uses.entry(node).or_default().extend(slots);
        }
        let mut next = 0;
        let mut seen = Set::new();
        loop {
            while next < self.jobs.len() {
                self.visit(b, next)?;
                next += 1;
            }
            let seeds = (!self.projections.is_empty() && !self.closures.is_empty())
                .then(|| self.uses.clone());
            self.propagate_data(b.world)?;
            let mut pending = vec![];
            for &(frame, i) in &self.closures {
                let Op::Closure(name) = &i.op else {
                    unreachable!()
                };
                let Frame { body, solver, .. } = &self.jobs[frame];
                let ty = solver.resolve(&body.types[i.dst]);
                let types = self
                    .uses
                    .get(&(frame, i.dst))
                    .cloned()
                    .unwrap_or_else(|| Set::from([ty]));
                let params = i
                    .args
                    .iter()
                    .map(|v| solver.resolve(&body.types[v.reg()]))
                    .collect::<Vec<_>>();
                for sig in types {
                    if seen.insert((frame, i.dst, sig.clone())) {
                        pending.push((frame, i, name, sig, params.clone()));
                    }
                }
            }
            if pending.is_empty() {
                return Ok(());
            }
            if let Some(seeds) = seeds {
                self.restore(seeds);
            }
            for (frame, i, name, sig, params) in pending {
                self.bind(b, frame, i, name, sig, params)?;
            }
        }
    }
}
impl Adapters {
    pub(crate) fn infer(
        world: &LayoutContext<'_>,
        module: &Module,
        body: &FunctionIr,
        solver: &Solver,
        outputs: Option<&[Ty]>,
        inherited: &Map<Ty, Vec<Ty>>,
        indirect: &Indirect,
    ) -> Result<Self> {
        let mut demands = Demands {
            inherited: inherited.clone(),
            ..Default::default()
        };
        let result = solver.resolve(&body.result);
        let fallback = (outputs.is_none() && matches!(result, Ty::Forall(..)))
            .then(|| indirect.slots(&result));
        let outputs = outputs.or(fallback.as_deref());
        if let Some(outputs) = outputs {
            for block in &body.blocks {
                if let End::Return(v) = block.end {
                    demands
                        .uses
                        .entry((0, v.reg()))
                        .or_default()
                        .extend(outputs.iter().cloned());
                }
            }
        }
        demands.collect(
            &Context {
                world,
                module,
                indirect,
            },
            body,
            solver,
        )?;
        let layouts = demands.layouts(0);
        let inputs = demands
            .inputs
            .into_iter()
            .map(|(id, node)| (id, demands.uses[&node].iter().cloned().collect()))
            .chain(demands.indirect)
            .collect();
        let mut slots = Slots::new();
        for ((frame, reg), uses) in demands.uses {
            if frame != 0 || reg >= body.types.len() {
                continue;
            }
            if !matches!(
                solver.resolve(&body.types[reg]),
                Ty::Fn(..) | Ty::Forall(..)
            ) {
                return Err(unsupported(body.at, "non-function polymorphism"));
            }
            let uses = uses.into_iter().collect::<Vec<_>>();
            slots.insert(reg, uses);
        }
        Ok(Self {
            layouts,
            slots,
            inputs,
        })
    }
}
