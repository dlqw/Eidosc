//! Consuming uses propagate backwards across calls and block arguments.
//! A readonly field can then inherit the lifetime of a borrowed parent.
//! The reverse is unnecessary: escaping fields acquire their own references.
use super::*;

#[derive(Default)]
pub(crate) struct Borrows(Map<String, ReadOnly>);

struct ReadOnly {
    arity: usize,
    arguments: Set<usize>,
    registers: Set<Reg>,
}

type Source<'a> = (&'a str, Reg);
#[derive(Default)]
struct Uses<'a> {
    consumed: Set<Source<'a>>,
    sources: Map<Source<'a>, Vec<Source<'a>>>,
}
fn target(i: &Instruction) -> Option<&str> {
    if let Op::Invoke(n) = &i.op {
        return Some(n);
    }
    let Op::Direct(c) = &i.op else { return None };
    c.static_target()
}

impl End {
    pub(super) fn successors(&self) -> impl Iterator<Item = &Edge> {
        match self {
            End::Branch(_, _, a, b) => [Some(a), Some(b)],
            End::Jump(edge) => [Some(edge), None],
            _ => [None, None],
        }
        .into_iter()
        .flatten()
    }
}

impl<'a> Uses<'a> {
    fn body(&mut self, module: &'a Module, name: &'a str, f: &'a FunctionIr) {
        for (reg, ty) in f.types.iter().enumerate() {
            if matches!(ty, Ty::Forall(..)) {
                self.consumed.insert((name, reg));
            }
        }
        for block in &f.blocks {
            for i in &block.code {
                if let Op::Construct {
                    reuse: Some(value), ..
                } = i.op
                {
                    self.consumed.insert((name, value.reg()));
                }
                if i.op.borrows_inputs() {
                    continue;
                }
                let callee = target(i).and_then(|key| {
                    let params = &module.bodies.get(key)?.blocks[0].params;
                    (params.len() == i.args.len()).then_some((key, params))
                });
                for (k, arg) in i.args.iter().enumerate() {
                    let source = (name, arg.reg());
                    if let Some((key, params)) = callee {
                        self.sources
                            .entry((key, params[k]))
                            .or_default()
                            .push(source);
                    } else {
                        self.consumed.insert(source);
                    }
                }
            }
            if let End::Return(v) = block.end {
                self.consumed.insert((name, v.reg()));
            }
            for edge in block.end.successors() {
                for (&param, arg) in f.blocks[edge.target].params.iter().zip(&edge.args) {
                    self.sources
                        .entry((name, param))
                        .or_default()
                        .push((name, arg.reg()));
                }
            }
        }
    }

    fn propagate(&mut self) {
        let mut pending = self.consumed.iter().copied().collect::<Vec<_>>();
        while let Some(param) = pending.pop() {
            for source in self.sources.remove(&param).unwrap_or_default() {
                if self.consumed.insert(source) {
                    pending.push(source);
                }
            }
        }
    }
}

impl Borrows {
    pub fn infer(module: &Module, w: &World) -> Self {
        let mut uses = Uses::default();
        for (name, f) in &module.bodies {
            if w.functions
                .get(name)
                .is_some_and(|def| def.head.has("export") || def.head.has("requireSimd"))
            {
                uses.consumed
                    .extend(f.blocks[0].params.iter().map(|&reg| (name.as_str(), reg)));
            } else {
                uses.body(module, name, f)
            }
        }
        uses.propagate();
        let mut result = Self::default();
        for (name, f) in &module.bodies {
            let params = &f.blocks[0].params;
            let registers = (0..f.types.len())
                .filter(|&r| !uses.consumed.contains(&(name, r)))
                .collect::<Set<_>>();
            let arguments = params
                .iter()
                .enumerate()
                .filter_map(|(k, r)| registers.contains(r).then_some(k))
                .collect::<Set<_>>();
            if !arguments.is_empty() {
                result.0.insert(
                    name.clone(),
                    ReadOnly {
                        arity: params.len(),
                        arguments,
                        registers,
                    },
                );
            }
        }
        result
    }
    pub fn read_only(&self, name: &str, index: usize) -> bool {
        self.0
            .get(name)
            .is_some_and(|body| body.arguments.contains(&index))
    }

    /// Every inherited root is kept alive by an outer frame, including
    /// through tail calls. A join may remain borrowed only if *all* incoming
    /// edges have that guarantee. Mixed joins acquire at the edge instead.
    pub fn extend(
        &self,
        name: &str,
        f: &FunctionIr,
        borrowed: &mut Set<Reg>,
        repr: &[String],
    ) -> Result<()> {
        if borrowed.is_empty() {
            return Ok(());
        }
        let info = self
            .0
            .get(name)
            .ok_or_else(|| invalid(f.at, "missing borrow summary"))?;
        let eligible = |r: Reg| info.registers.contains(&r) && repr[r].contains("ptr");
        let mut owned = Set::new();
        for label in ownership::order(f)? {
            let block = &f.blocks[label];
            if label != 0 {
                borrowed.extend(
                    block
                        .params
                        .iter()
                        .copied()
                        .filter(|&r| eligible(r) && !owned.contains(&r)),
                );
            }
            for i in &block.code {
                if (matches!(i.op, Op::Project(..)) || i.op.reads_element())
                    && eligible(i.dst)
                    && borrowed.contains(&i.args[0].reg())
                {
                    borrowed.insert(i.dst);
                }
            }
            for edge in block.end.successors() {
                for (&param, arg) in f.blocks[edge.target].params.iter().zip(&edge.args) {
                    if !borrowed.contains(&arg.reg()) {
                        owned.insert(param);
                    }
                }
            }
        }
        Ok(())
    }

    /// The loop owns its environment through the last iteration. A
    /// read-only capture therefore never needs an iteration-local owner.
    pub fn captures(&self, name: &str, held: &[Operand], repr: &[String]) -> Set<usize> {
        self.0
            .get(name)
            .map(|body| &body.arguments)
            .into_iter()
            .flatten()
            .copied()
            .filter(|&k| held.get(k).is_some_and(|v| repr[v.reg()].contains("ptr")))
            .collect()
    }
    pub fn call(&self, i: &Instruction, inherited: &Set<Reg>, repr: &[String]) -> Set<usize> {
        let Some(indices) = target(i)
            .and_then(|key| self.0.get(key))
            .filter(|body| body.arity == i.args.len())
            .map(|body| &body.arguments)
        else {
            return Set::new();
        };
        // A repeated argument whose final use is in this very call has no
        // surviving owner. Its consuming alias may be released first.
        indices
            .iter()
            .copied()
            .filter(|&k| {
                let Some(arg) = i.args.get(k) else {
                    return false;
                };
                let r = arg.reg();
                repr[r].contains("ptr")
                    && (inherited.contains(&r)
                        || matches!(arg, Operand::Dup(_))
                            && !i.args.iter().any(|v| matches!(v,Operand::Take(s) if *s==r)))
            })
            .collect()
    }
}
