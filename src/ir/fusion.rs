//! A range contributes no observable work between its bounds and a consumer.
//! Keep evaluation of both bounds at the original program point. Only the
//! single-use array disappears, before liveness and ownership are computed.
use super::*;

fn counts(body: &FunctionIr) -> Vec<usize> {
    let mut counts = vec![0; body.types.len()];
    let mut count = |value: &Operand| counts[value.reg()] += 1;
    for block in &body.blocks {
        for i in &block.code {
            i.args.iter().for_each(&mut count);
        }
        if let End::Branch(_, subject, ..) | End::Return(subject) = &block.end {
            count(subject);
        }
        for edge in block.end.successors() {
            edge.args.iter().for_each(&mut count);
        }
    }
    counts
}

fn builtin(op: &Op, name: &str) -> bool {
    matches!(op, Op::Direct(c) if c.name == name && matches!(c.evidence, Evidence::Ordinary))
}

fn fuse(call: &mut Callee, arity: usize) -> Option<()> {
    let target = match (call.name.as_str(), &call.evidence, arity) {
        ("fold", Evidence::Ordinary, 3) => "#fold.range",
        ("filter", Evidence::Ordinary, 2) => "#filter.range",
        ("map", Evidence::Static(key), 2) if key == "#map_array" => "#map.range",
        _ => return None,
    };
    // Only the last arrow changes. Keep the precise effect on saturation,
    // even for an open row or a function-valued accumulator.
    let mut tail = &mut call.signature;
    for _ in 1..arity {
        let Ty::Fn(_, _, result) = tail else {
            return None;
        };
        tail = result;
    }
    let Ty::Fn(_, effect, result) = tail else {
        return None;
    };
    let last = Ty::name("i32").arrow((**effect).clone(), (**result).clone());
    *tail = Ty::name("i32").arrow(Ty::pure(), last);
    call.name = target.into();
    call.evidence = Evidence::Ordinary;
    Some(())
}

pub(super) fn ranges(body: &mut FunctionIr) {
    let instructions = || body.blocks.iter().flat_map(|b| &b.code);
    if !instructions().any(|i| builtin(&i.op, "range")) {
        return;
    }
    let uses = counts(body);
    let mut bounds = Map::new();
    for i in instructions() {
        if uses[i.dst] == 1
            && builtin(&i.op, "range")
            && let [lo, hi] = i.args.as_slice()
        {
            bounds.insert(i.dst, [*lo, *hi]);
        }
    }
    let mut removed = Set::new();
    for i in body.blocks.iter_mut().flat_map(|b| &mut b.code) {
        let (Op::Direct(call), Some(xs)) = (&mut i.op, i.args.last()) else {
            continue;
        };
        let Some(range) = bounds.get(&xs.reg()) else {
            continue;
        };
        if fuse(call, i.args.len()).is_none() {
            continue;
        }
        removed.insert(xs.reg());
        i.args.pop();
        i.args.extend(range);
    }
    if !removed.is_empty() {
        body.rewrite(&removed, |_| {});
    }
}

// A closed, straight-line scalar callback cannot observe whether the
// preceding map has finished. Division, calls and effects are excluded:
// a later callback could otherwise fail before an earlier one.
fn arithmetic<'a>(
    module: &'a Module,
    def: &Instruction,
    arity: usize,
) -> Option<(&'a FunctionIr, String)> {
    let Op::Closure(key) = &def.op else {
        return None;
    };
    let f = module.bodies.get(key)?;
    if !def.args.is_empty()
        || f.arity != arity
        || f.blocks[0].params.len() != arity
        || !matches!(f.blocks[0].end, End::Return(_))
        || !f.types.iter().all(|t| {
            crate::numeric::Integer::of(t).is_some() || matches!(t.root(), "bool" | "f32" | "f64")
        })
        || !f.blocks[0].code.iter().all(|i| match &i.op {
            Op::Literal(_) => true,
            Op::Binary(op) => matches!(
                op.as_str(),
                "+" | "-" | "*" | "==" | "!=" | "<" | ">" | "<=" | ">="
            ),
            _ => false,
        })
    {
        return None;
    }
    Some((f, key.clone()))
}

fn definition(block: &Block, reg: Reg) -> Option<&Instruction> {
    block.code.iter().find(|i| i.dst == reg)
}

struct Reduction<'a> {
    step: &'a Instruction,
    seed: &'a Instruction,
    fold: &'a Instruction,
    wrapped: bool,
}

// Recognize a left fold either directly or behind a unary definition
// whose only other work is constructing the callback and a scalar seed.
fn reduction<'a>(
    module: &'a Module,
    block: &'a Block,
    call: &'a Instruction,
    xs: Reg,
) -> Option<Reduction<'a>> {
    let (body, fold, input, wrapped) = if call.scalar_list_fold() {
        (block, call, xs, false)
    } else {
        let Op::Direct(c) = &call.op else { return None };
        if call.args.len() != 1
            || call.args[0].reg() != xs
            || !matches!(c.evidence, Evidence::Ordinary)
        {
            return None;
        }
        let body = &module.bodies.get(&c.name)?.blocks[0];
        let [input] = body.params.as_slice() else {
            return None;
        };
        let [_, _, fold] = body.code.as_slice() else {
            return None;
        };
        if !fold.scalar_list_fold() || !matches!(body.end,End::Return(v) if v.reg()==fold.dst) {
            return None;
        }
        (body, fold, *input, true)
    };
    if fold.args[2].reg() != input {
        return None;
    }
    let step = definition(body, fold.args[0].reg())?;
    let seed = definition(body, fold.args[1].reg())?;
    matches!(seed.op, Op::Literal(_)).then_some(Reduction {
        step,
        seed,
        fold,
        wrapped,
    })
}

struct Pipeline {
    mapper: Reg,
    mapped: Reg,
    consume: Reg,
    closure: String,
    combined: FunctionIr,
    fold: Instruction,
    seed: Option<Op>,
}

fn pipeline(
    module: &Module,
    block: &Block,
    pair: &[Instruction],
    uses: &[usize],
    name: String,
) -> Option<Pipeline> {
    let [map, call] = pair else { return None };
    if !map.standard_list_map() || uses[map.dst] != 1 || uses[map.args[0].reg()] != 1 {
        return None;
    }
    let mapper = definition(block, map.args[0].reg())?;
    let (map_fn, first) = arithmetic(module, mapper, 1)?;
    let reduction = reduction(module, block, call, map.dst)?;
    let (step_fn, second) = arithmetic(module, reduction.step, 2)?;
    let (m_in, m_out) = map_fn.signature.split(1);
    let (s_in, s_out) = step_fn.signature.split(2);
    let input = m_in[0].clone();
    if s_in[1] != m_out || s_in[0] != s_out {
        return None;
    }
    let step_type = s_out
        .clone()
        .arrow(Ty::pure(), input.clone().arrow(Ty::pure(), s_out.clone()));
    let combined = FunctionIr {
        required_tails: Set::new(),
        schemes: Set::new(),
        bindings: Map::new(),
        signature: step_type.clone(),
        arity: 2,
        result: s_out.clone(),
        types: vec![s_out.clone(), input.clone(), m_out, s_out.clone()],
        at: map.at,
        blocks: vec![Block {
            params: vec![0, 1],
            discard: vec![],
            code: vec![
                Instruction {
                    at: map.at,
                    dst: 2,
                    op: Op::Invoke(first),
                    args: vec![Operand::Take(1)],
                    unused: false,
                },
                Instruction {
                    at: call.at,
                    dst: 3,
                    op: Op::Invoke(second),
                    args: vec![Operand::Take(0), Operand::Take(2)],
                    unused: false,
                },
            ],
            end: End::Return(Operand::Take(3)),
        }],
    };
    let mut fold = reduction.fold.clone();
    let Op::Direct(c) = &mut fold.op else {
        return None;
    };
    c.signature = step_type.arrow(
        Ty::pure(),
        s_out.clone().arrow(
            Ty::pure(),
            Ty::name("List").app(input).arrow(Ty::pure(), s_out),
        ),
    );
    fold.at = call.at;
    fold.dst = call.dst;
    fold.args[0] = Operand::Take(mapper.dst);
    let seed = reduction.wrapped.then(|| reduction.seed.op.clone());
    if reduction.wrapped {
        fold.args[1] = Operand::Take(map.dst);
    }
    fold.args[2] = map.args[1];
    Some(Pipeline {
        mapper: mapper.dst,
        mapped: map.dst,
        consume: call.dst,
        closure: name,
        combined,
        fold,
        seed,
    })
}

pub(super) fn list_folds(module: &mut Module) {
    let mut plans = vec![];
    for (name, body) in &module.bodies {
        let mut uses = None;
        for block in &body.blocks {
            for pair in block.code.windows(2) {
                if !pair[0].standard_list_map() {
                    continue;
                }
                let id = format!("#list.fold.{}", plans.len());
                if let Some(p) = pipeline(
                    module,
                    block,
                    pair,
                    uses.get_or_insert_with(|| counts(body)),
                    id,
                ) {
                    plans.push((name.clone(), p));
                }
            }
        }
    }
    for (name, p) in plans {
        let body = module.bodies.get_mut(&name).unwrap();
        body.types[p.mapper] = p.combined.signature.clone();
        let mut removed = Set::new();
        if p.seed.is_some() {
            body.types[p.mapped] = p.combined.result.clone();
        } else {
            removed.insert(p.mapped);
            // The original step closure may have other users. A dead closure
            // with no captures is harmless and will disappear during lowering.
        }
        for bindings in body.bindings.values_mut() {
            bindings.retain(|b| b.reg != p.mapper && b.reg != p.mapped);
        }
        body.rewrite(&removed, |i| {
            if i.dst == p.mapper {
                i.op = Op::Closure(p.closure.clone());
            }
            if i.dst == p.mapped {
                i.op = p.seed.clone().unwrap();
                i.args.clear();
            }
            if i.dst == p.consume {
                *i = p.fold.clone();
            }
        });
        module.bodies.insert(p.closure, p.combined);
    }
}
