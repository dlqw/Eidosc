//! Defunctionalize nonescaping applications before ownership scheduling.
//! A prefix may feed several later calls in different blocks. Its fields
//! are SSA operands, so replaying the prefix never re-evaluates an argument.
use super::*;

struct Prefix<'a> {
    root: &'a Instruction,
    previous: Option<(Reg, Operand)>,
    remaining: usize,
}

#[derive(Default)]
struct Uses<'a> {
    prefixes: Map<Reg, Prefix<'a>>,
    saturated: Map<Reg, Reg>,
    escapes: Set<Reg>,
    live: Set<Reg>,
}

impl<'a> Uses<'a> {
    fn escape(&mut self, arg: Operand) {
        if let Some(prefix) = self.prefixes.get(&arg.reg()) {
            self.live.insert(arg.reg());
            self.escapes.insert(prefix.root.dst);
        }
    }

    fn visit(&mut self, w: &World, module: &Module, body: &FunctionIr, i: &'a Instruction) {
        if let (Op::Apply, [f, arg]) = (&i.op, i.args.as_slice()) {
            if let Some(prev) = self.prefixes.get(&f.reg()) {
                if prev.remaining == 1 {
                    self.saturated.insert(i.dst, f.reg());
                } else {
                    self.prefixes.insert(
                        i.dst,
                        Prefix {
                            root: prev.root,
                            remaining: prev.remaining - 1,
                            previous: Some((f.reg(), *arg)),
                        },
                    );
                }
            }
            return;
        }
        let remaining = match &i.op {
            Op::Partial(c) => {
                // A selected method may return a function before the last
                // arrow. Use the implementation arity known to verification.
                let Some(remaining) = verify::evidence_arity(w, c, None)
                    .and_then(|arity| arity.checked_sub(i.args.len()))
                else {
                    return;
                };
                remaining
            }
            Op::Closure(n) => module.bodies[n].arity,
            _ => return,
        };
        // Quantified operands travel through adapter tables. Keep their
        // existing packing and projection sites until demands are known.
        if body.types[i.dst].quantified()
            || i.args
                .iter()
                .any(|v| body.schemes.contains(&v.reg()) || body.types[v.reg()].quantified())
        {
            return;
        }
        self.prefixes.insert(
            i.dst,
            Prefix {
                root: i,
                remaining,
                previous: None,
            },
        );
    }

    fn analyze(
        w: &World,
        module: &Module,
        body: &'a FunctionIr,
        captured: &'a Map<Reg, Instruction>,
    ) -> Result<Self> {
        let mut uses = Self::default();
        for i in captured.values() {
            uses.visit(w, module, body, i);
        }
        let order = ownership::order(body)?;
        for &id in &order {
            let block = &body.blocks[id];
            for i in &block.code {
                uses.visit(w, module, body, i);
            }
        }
        // Only saturated applications can run the body. Walk uses backwards
        // so a discarded closure cannot keep its own captured prefixes alive.
        for &id in order.iter().rev() {
            let block = &body.blocks[id];
            match &block.end {
                End::Return(v) => uses.escape(*v),
                End::Jump(e) => e.args.iter().for_each(|&v| uses.escape(v)),
                End::Branch(_, v, a, b) => {
                    uses.escape(*v);
                    a.args.iter().chain(&b.args).for_each(|&v| uses.escape(v));
                }
                _ => {}
            }
            for i in block.code.iter().rev() {
                if uses.prefixes.contains_key(&i.dst) && !uses.live.contains(&i.dst) {
                    continue;
                }
                if let (Op::Apply, [f, arg]) = (&i.op, i.args.as_slice()) {
                    uses.live.insert(f.reg());
                    uses.escape(*arg);
                } else {
                    for &arg in &i.args {
                        uses.escape(arg);
                    }
                }
            }
        }
        Ok(uses)
    }

    fn plan(&self, w: &World) -> Map<Reg, Option<(Op, Vec<Operand>)>> {
        let mut edits = Map::new();
        for (&dest, &last) in &self.saturated {
            let root = self.prefixes[&last].root;
            if self.escapes.contains(&root.dst) {
                continue;
            }
            let mut extra = vec![];
            let mut current = last;
            while let Some((prev, arg)) = self.prefixes[&current].previous {
                extra.push(arg);
                current = prev;
            }
            let mut args = root.args.clone();
            args.extend(extra.into_iter().rev());
            let op = match &root.op {
                Op::Closure(n) => Op::Invoke(n.clone()),
                Op::Partial(c) if matches!(w.names[&c.name].origin, Origin::Constructor(_)) => {
                    Op::Construct {
                        tag: c.name.clone(),
                        reuse: None,
                    }
                }
                Op::Partial(c) => Op::Direct(c.clone()),
                _ => unreachable!(),
            };
            edits.insert(dest, Some((op, args)));
        }
        for (&r, prefix) in &self.prefixes {
            if !self.live.contains(&r) || !self.escapes.contains(&prefix.root.dst) {
                edits.insert(r, None);
            }
        }
        edits
    }
}

// A lifted match returns a function on each successful arm. Preserve
// evaluation of the selector, including its effects. Only rewrite the
// subsequent apply if every arm returns the same capture-free function.
fn returned_target<'a>(w: &World, body: &'a FunctionIr) -> Option<&'a Callee> {
    let mut target: Option<&Callee> = None;
    for b in &body.blocks {
        let End::Return(value) = b.end else { continue };
        let i = b.code.iter().find(|i| i.dst == value.reg())?;
        let Op::Partial(c) = &i.op else { return None };
        let symbol = w.names.get(&c.name)?;
        if !i.args.is_empty()
            || !matches!(c.evidence, Evidence::Ordinary)
            || !matches!(symbol.origin, Origin::Function)
            || symbol.arity != 1
            || c.signature != body.result
            || c.signature.quantified()
            || !c.signature.vars().is_empty()
            || target.is_some_and(|prev| prev.name != c.name)
        {
            return None;
        }
        target = Some(c);
    }
    target
}

pub(super) fn resolve_returns(w: &World, module: &mut Module) {
    let targets = module
        .bodies
        .iter()
        .filter_map(|(name, f)| {
            if !matches!(f.result, Ty::Fn(..)) {
                return None;
            }
            returned_target(w, f).map(|c| (name.clone(), c.clone()))
        })
        .collect::<Map<_, _>>();
    if targets.is_empty() {
        return;
    }
    for body in module.bodies.values_mut() {
        let mut known = Map::new();
        for i in body.blocks.iter().flat_map(|b| &b.code) {
            let key = match &i.op {
                Op::Invoke(name) => name.as_str(),
                Op::Direct(c) if matches!(c.evidence, Evidence::Ordinary) => &c.name,
                _ => continue,
            };
            if let Some(c) = targets.get(key)
                && c.signature == body.types[i.dst]
            {
                known.insert(i.dst, c);
            }
        }
        for i in body.blocks.iter_mut().flat_map(|b| &mut b.code) {
            if matches!(i.op, Op::Apply)
                && let Some(&c) = known.get(&i.args[0].reg())
            {
                i.op = Op::Direct(c.clone());
                i.args.remove(0);
            }
        }
    }
}

pub(super) fn eliminate(
    w: &World,
    module: &Module,
    body: &mut FunctionIr,
    captured: &Map<Reg, Instruction>,
) -> Result<()> {
    if captured.is_empty()
        && !body
            .blocks
            .iter()
            .flat_map(|b| &b.code)
            .any(|i| matches!(i.op, Op::Closure(_) | Op::Partial(_)))
    {
        return Ok(());
    }
    let mut edits = Uses::analyze(w, module, body, captured)?.plan(w);
    if edits.is_empty() {
        return Ok(());
    }
    let removed = edits
        .iter()
        .filter_map(|(&r, edit)| edit.is_none().then_some(r))
        .collect::<Set<_>>();
    body.rewrite(&removed, |i| {
        if let Some(Some((op, mut args))) = edits.remove(&i.dst) {
            args.push(i.args[1]);
            i.op = op;
            i.args = args;
        }
    });
    Ok(())
}
