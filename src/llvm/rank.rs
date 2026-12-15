//! An unknown unary consumer can point at different rank-two functions.
//! Direct calls retain the precise table of each definition. Indirect
//! calls pass the union of all reachable demands for that quantifier and
//! a bridge projects it onto the callee's own ABI, preserving tail calls.
use super::*;

pub(super) enum Output {
    Unit(LlvmUnit),
    Widen(Indirect),
}

struct Bridge {
    name: String,
    target: String,
    args: Vec<Ty>,
    output: Ty,
    at: usize,
}

pub(super) struct Pass {
    pub indirect: Indirect,
    fields: Option<Indirect>,
    targets: Map<String, Map<usize, Vec<Ty>>>,
    bridges: Vec<Bridge>,
}

impl Pass {
    pub fn new(indirect: Indirect) -> Self {
        Self {
            indirect,
            fields: None,
            targets: Map::new(),
            bridges: Vec::new(),
        }
    }
    /// Projections and universal results share one layout across functions.
    /// Seed each consumer with the last known set of slots.
    pub fn fields_ready(
        &mut self,
        w: &LayoutContext<'_>,
        module: &Module,
        body: &FunctionIr,
        types: &[Ty],
        adapters: &Adapters,
    ) -> Result<bool> {
        let mut ready = true;
        for i in body.blocks.iter().flat_map(|b| &b.code) {
            let ty = &types[i.dst];
            if matches!(i.op, Op::Instantiate) {
                let source = &types[i.args[0].reg()];
                ready &= self.projection_ready(w, module, source, ty, i.at)?;
            }
            for (_, field) in i.quantified_fields(w, ty)? {
                if let Some(witness) = self.indirect.display_witness(w, &field, i.at)? {
                    let next = self.fields.get_or_insert_with(|| self.indirect.clone());
                    next.require(&field, &[witness], i.at)?;
                    ready = false;
                }
            }
            if i.publishes_scheme(body) {
                let slots = adapters
                    .slots
                    .get(&i.dst)
                    .ok_or_else(|| unsupported(i.at, "missing field adapter table"))?;
                let previous = self.indirect.slots(ty);
                if !previous.iter().all(|t| slots.binary_search(t).is_ok()) {
                    return Err(unsupported(i.at, "inconsistent quantified field layout"));
                }
                if slots.len() > previous.len() {
                    let next = self.fields.get_or_insert_with(|| self.indirect.clone());
                    next.require(ty, slots, i.at)?;
                    ready = false;
                }
            }
        }
        Ok(ready)
    }

    // A conversion of a generalized aggregate may narrow a scheme that
    // contains an outer type parameter. Propagate concrete projection
    // demands back to the source before committing its physical layout.
    fn projection_ready(
        &mut self,
        w: &World,
        module: &Module,
        source: &Ty,
        target: &Ty,
        at: usize,
    ) -> Result<bool> {
        if matches!(source, Ty::Fn(..) | Ty::Forall(..)) || source.vars().is_empty() {
            return Ok(true);
        }
        let mut ready = true;
        for (from, to) in module
            .instance_shape(&w.layouts(), source, target, at)?
            .schemes
        {
            let required = self.indirect.slots(&to);
            let available = self.indirect.slots(&from);
            if required.iter().any(|t| available.binary_search(t).is_err()) {
                let next = self.fields.get_or_insert_with(|| self.indirect.clone());
                next.require(&from, required, at)?;
                ready = false;
            }
        }
        Ok(ready)
    }

    pub fn input(&self, t: &Ty) -> Ty {
        if matches!(t, Ty::Forall(..)) {
            Ty::adapter_table(self.indirect.slots(t).to_vec())
        } else {
            t.clone()
        }
    }
    pub fn observe(&mut self, name: &str, body: &FunctionIr, adapters: &Adapters) {
        for (k, &r) in body.blocks[0].params.iter().enumerate() {
            if matches!(body.types[r], Ty::Forall(..)) {
                self.targets
                    .entry(name.into())
                    .or_default()
                    .insert(k, adapters.slots[&r].clone());
            }
        }
    }
}

impl Backend<'_> {
    pub fn ranked_adapter(
        &mut self,
        target: &str,
        held: &[Ty],
        signature: &Ty,
        left: usize,
        at: usize,
    ) -> Result<String> {
        let (args, output) = signature.split(left);
        if !args.iter().chain(held).any(|t| matches!(t, Ty::Forall(..))) {
            return self.adapter(target, held, signature, left, at);
        }
        let physical = Ty::fun(args.iter().map(|t| self.rank.input(t)), output.clone());
        let name = self.lifted_name();
        self.rank.bridges.push(Bridge {
            name: name.clone(),
            target: target.into(),
            args: held.iter().cloned().chain(args).collect(),
            output,
            at,
        });
        let captures = held.iter().map(|t| self.rank.input(t)).collect::<Vec<_>>();
        self.adapter(&name, &captures, &physical, left, at)
    }

    // Materializing a new entry may expose another first-class consumer.
    // Publish only a fixed point. Parameter sets grow monotonically, and
    // every new concrete instance obeys the usual type expansion check.
    pub fn finish_rank(&mut self) -> Result<Option<Indirect>> {
        if let Some(next) = self.rank.fields.take() {
            return Ok(Some(next));
        }
        let bridges = std::mem::take(&mut self.rank.bridges);
        if bridges.is_empty() {
            return Ok(None);
        }
        let mut next = self.rank.indirect.clone();
        for bridge in &bridges {
            for (k, t) in bridge.args.iter().enumerate() {
                if matches!(t, Ty::Forall(..)) {
                    next.require(t, bridge.entries(&self.rank, k)?, bridge.at)?;
                }
            }
        }
        if next != self.rank.indirect {
            return Ok(Some(next));
        }
        for bridge in bridges {
            bridge.emit(self)?;
        }
        Ok(None)
    }
}

impl Bridge {
    fn entries<'a>(&self, pass: &'a Pass, k: usize) -> Result<&'a [Ty]> {
        pass.targets
            .get(&self.target)
            .and_then(|m| m.get(&k))
            .map(Vec::as_slice)
            .ok_or_else(|| {
                unsupported(
                    self.at,
                    format!("missing quantified parameter {k} of {}", self.target),
                )
            })
    }
    fn emit(self, b: &mut Backend<'_>) -> Result<()> {
        let mut code = String::new();
        let mut params = Vec::new();
        let mut arguments = Vec::new();
        let mut inputs = Vec::new();
        for (k, t) in self.args.iter().enumerate() {
            let repr = layout::ty(b.world, &b.rank.input(t), self.at)?;
            params.push(format!("{repr} %r{k}"));
            let (ty, value) = if matches!(t, Ty::Forall(..)) {
                let needed = self.entries(&b.rank, k)?.to_vec();
                let from = b.rank.indirect.slots(t).to_vec();
                let ty = layout::ty(b.world, &Ty::adapter_table(needed.clone()), self.at)?;
                let table = poly::TableValue {
                    slots: &from,
                    repr: &repr,
                    reg: k,
                    at: self.at,
                };
                let value = table.transfer(b, &mut code, &needed, &ty, &format!("rank{k}"))?;
                (ty, value)
            } else {
                (repr, format!("%r{k}"))
            };
            arguments.push(format!("{ty} {value}"));
            inputs.push(ty);
        }
        let ret = layout::ty(b.world, &self.output, self.at)?;
        b.calls.check(&self.target, inputs, &ret, self.at)?;
        writeln!(b.output,"define internal {ret} @{}({}) {{\n{code}  %result = tail call {ret} @{}({})\n  ret {ret} %result\n}}", self.name,params.join(", "),self.target,arguments.join(", ")).unwrap();
        Ok(())
    }
}
