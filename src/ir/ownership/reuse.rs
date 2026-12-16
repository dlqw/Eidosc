//! A successful tag test exposes a cell even if its fields are wildcards.
//! Carry that proof only through a straight sequence of pattern tests.
//! Assignment happens before ownership scheduling, so the failure edges
//! still release exactly the values that are dead on those paths.
use super::*;
use std::collections::VecDeque;

fn heap(w: &World, ty: &Ty) -> bool {
    w.data.get(ty.root()).is_some_and(|data| data.recursive)
}

pub(super) fn matched(f: &FunctionIr, w: &World, order: &[Label]) -> Vec<Vec<Reg>> {
    let mut incoming = vec![0; f.blocks.len()];
    for edge in f.blocks.iter().flat_map(|b| b.end.successors()) {
        incoming[edge.target] += 1;
    }
    let mut roots = vec![vec![]; f.blocks.len()];
    for &id in order {
        let block = &f.blocks[id];
        let End::Branch(test, subject, yes, _) = &block.end else {
            continue;
        };
        if incoming[yes.target] != 1 || !yes.args.is_empty() {
            continue;
        }
        // A projection-only block cannot consume a candidate itself. Move
        // the chain instead of repeatedly cloning long nested patterns.
        let mut chain = if block.code.iter().all(|i| matches!(i.op, Op::Project(..))) {
            std::mem::take(&mut roots[id])
        } else {
            vec![]
        };
        if let Test::Tag(n) = test
            && w.names.get(n).is_some_and(|s| s.arity != 0)
            && heap(w, &f.types[subject.reg()])
        {
            chain.push(subject.reg());
        }
        roots[yes.target] = chain;
    }
    roots
}

pub(super) fn assign(
    code: &mut [Instruction],
    types: &[Ty],
    w: &World,
    matched: &[Reg],
    live: &Live,
) {
    if !code.iter().any(|i| {
        matches!(i.op, Op::Construct { .. }) && !i.args.is_empty() && heap(w, &types[i.dst])
    }) {
        return;
    }
    let mut last = Map::new();
    for (index, i) in code.iter().enumerate() {
        for arg in &i.args {
            last.insert(arg.reg(), index);
        }
    }
    // Prefer an outer cell. Destroying its old payload can make the next
    // inner cell unique before the following allocation checks its count.
    let mut ready = Map::<&Ty, VecDeque<Reg>>::new();
    let mut inserted = Set::new();
    for &r in matched {
        if !live.contains(&r) && !last.contains_key(&r) && inserted.insert(r) {
            ready.entry(&types[r]).or_default().push_back(r);
        }
    }
    for (index, i) in code.iter_mut().enumerate() {
        match &mut i.op {
            Op::Direct(_) | Op::Invoke(_) | Op::Apply => ready.clear(),
            Op::Project(Some(_), _) => {
                let parent = i.args[0].reg();
                if last.get(&parent) == Some(&index)
                    && !live.contains(&parent)
                    && heap(w, &types[parent])
                {
                    ready.entry(&types[parent]).or_default().push_back(parent);
                }
            }
            Op::Construct { reuse, .. } if !i.args.is_empty() => {
                *reuse = ready
                    .get_mut(&types[i.dst])
                    .and_then(VecDeque::pop_front)
                    .map(Take);
            }
            _ => {}
        }
    }
}
