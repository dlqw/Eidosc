//! Recover a saturated static call once the concrete receiver's instance
//! has been selected. A dictionary method may return a function before its
//! final arrow. Only the implementation's actual arity permits this rewrite.
use super::*;
use crate::solve::Solver;

fn saturated(w: &World, solver: &Solver, code: &[Instruction]) -> Option<(usize, Instruction)> {
    let first = code.first()?;
    let Op::Direct(c) = &first.op else {
        return None;
    };
    let Evidence::Parameter(class) = &c.evidence else {
        return None;
    };
    let signature = solver.resolve(&c.signature);
    if signature.dynamic_receiver(class) {
        return None;
    }
    let key = w.method(&c.name, &signature)?;
    let arity = if key == "#map_array" {
        w.names[&c.name].arity
    } else {
        w.names.get(&key)?.arity
    };
    let extra = arity.checked_sub(first.args.len())?;
    if extra == 0 || code.len() <= extra {
        return None;
    }
    let mut args = first.args.clone();
    let mut prev = first.dst;
    for apply in &code[1..=extra] {
        let [Operand::Take(r), arg] = apply.args.as_slice() else {
            return None;
        };
        if !matches!(apply.op, Op::Apply) || *r != prev || arg.reg() == prev {
            return None;
        }
        args.push(*arg);
        prev = apply.dst;
    }
    let mut callee = c.clone();
    callee.evidence = Evidence::Static(key);
    Some((
        extra,
        Instruction {
            at: first.at,
            dst: prev,
            op: Op::Direct(callee),
            args,
            unused: code[extra].unused,
        },
    ))
}

impl FunctionIr {
    pub(crate) fn specialize_calls(
        &self,
        w: &World,
        module: &Module,
        solver: &Solver,
    ) -> Result<Option<Self>> {
        let mut changed: Option<Self> = None;
        for (label, block) in self.blocks.iter().enumerate() {
            let mut edits = vec![];
            for (pos, _) in block.code.iter().enumerate() {
                if let Some((extra, call)) = saturated(w, solver, &block.code[pos..])
                    && !(pos + 1..=pos + extra).any(|k| self.bindings.contains_key(&(label, k)))
                {
                    edits.push((pos, extra, call))
                }
            }
            if edits.is_empty() {
                continue;
            }
            let body = changed.get_or_insert_with(|| self.clone());
            let code = &mut body.blocks[label].code;
            let mut next = Vec::with_capacity(code.len());
            let mut start = 0;
            let mut edits = edits.into_iter().peekable();
            for (pos, i) in std::mem::take(code).into_iter().enumerate() {
                if pos < start {
                    continue;
                }
                if let Some(bindings) = body.bindings.remove(&(label, pos)) {
                    body.bindings.insert((label, next.len()), bindings);
                }
                if edits.peek().is_some_and(|(at, _, _)| *at == pos) {
                    let (_, extra, call) = edits.next().unwrap();
                    next.push(call);
                    start = pos + extra + 1;
                } else {
                    next.push(i)
                }
            }
            if let Some(bindings) = body.bindings.remove(&(label, block.code.len())) {
                body.bindings.insert((label, next.len()), bindings);
            }
            *code = next;
        }
        if let Some(body) = &changed {
            verify::verify_in(body, w, module, Some(solver))?;
        }
        Ok(changed)
    }
}
