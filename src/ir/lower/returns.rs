//! Forward a returned block parameter to the jumps that supplied it.
//! Run before scheduling so each new exit gets its own ownership proof.
use super::*;

pub(super) fn forward(body: &mut FunctionIr) -> Result<()> {
    if !body.blocks.iter().any(|b| matches!(b.end, End::Jump(_))) {
        return Ok(());
    }
    let mut exits = Set::new();
    let mut removed = Set::new();
    for id in ownership::order(body)?.into_iter().rev() {
        let block = &mut body.blocks[id];
        if let End::Jump(e) = &block.end
            && exits.contains(&e.target)
            && let [value] = &*e.args
        {
            removed.insert(e.target);
            block.end = End::Return(*value);
        }
        if let End::Return(v) = block.end
            && block.params == [v.reg()]
            && block.code.is_empty()
            && !body.bindings.contains_key(&(id, 0))
        {
            exits.insert(id);
        }
    }
    // A conditional edge still needs a block to receive its argument.
    for block in &body.blocks {
        for edge in block.end.successors() {
            removed.remove(&edge.target);
        }
    }
    if !removed.is_empty() {
        compact(body, &removed);
    }
    Ok(())
}

fn compact(body: &mut FunctionIr, removed: &Set<Label>) {
    let mut labels = Vec::with_capacity(body.blocks.len());
    for (id, block) in std::mem::take(&mut body.blocks).into_iter().enumerate() {
        labels.push(body.blocks.len());
        if !removed.contains(&id) {
            body.blocks.push(block);
        }
    }
    for block in &mut body.blocks {
        match &mut block.end {
            End::Jump(e) => e.target = labels[e.target],
            End::Branch(_, _, a, b) => {
                a.target = labels[a.target];
                b.target = labels[b.target];
            }
            _ => {}
        }
    }
    for ((id, pos), vars) in std::mem::take(&mut body.bindings) {
        body.bindings.insert((labels[id], pos), vars);
    }
}
