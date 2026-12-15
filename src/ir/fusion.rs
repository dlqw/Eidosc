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
