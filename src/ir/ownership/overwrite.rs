//! A read can detach a managed element early if no later operation can
//! observe the empty slot. Track the next use of each array backwards
//! through the scheduled SSA graph. A fact maps an array to the SSA
//! index that will be overwritten on every path that keeps the array.
use super::*;

#[derive(Clone, Default)]
struct Overwrites(Map<Reg, Reg>);

impl Overwrites {
    fn edge(edge: &Edge, entry: &[Self]) -> Self {
        let mut facts = entry[edge.target].clone();
        // Passing a value to a block parameter creates another name for it.
        // Don't follow aliases or infer equality of unrelated index values.
        for arg in &edge.args {
            facts.0.remove(&arg.reg());
        }
        facts
    }

    fn outgoing(end: &End, entry: &[Self]) -> Self {
        match end {
            End::Jump(e) => Self::edge(e, entry),
            End::Branch(_, subject, yes, no) => {
                let mut left = Self::edge(yes, entry);
                let right = Self::edge(no, entry);
                // Scheduled drops are sorted by register. A destructor can
                // visit a detached slot because every managed edge is null.
                left.0.retain(|r, index| {
                    right.0.get(r) == Some(index) || no.drops.binary_search(r).is_ok()
                });
                for r in &yes.drops {
                    if let Some(&index) = right.0.get(r) {
                        left.0.insert(*r, index);
                    }
                }
                left.0.remove(&subject.reg());
                left
            }
            _ => Self::default(),
        }
    }

    fn visit(&mut self, i: &Instruction, moves: &mut Set<Reg>) {
        self.0.remove(&i.dst);
        if i.op.reads_element()
            && let [Dup(xs), index] = i.args.as_slice()
            && self.0.get(xs) == Some(&index.reg())
        {
            moves.insert(i.dst);
        }
        for arg in &i.args {
            self.0.remove(&arg.reg());
        }
        if let Op::Construct { reuse: Some(v), .. } = i.op {
            self.0.remove(&v.reg());
        }
        if let Op::Direct(c) = &i.op
            && matches!(c.name.as_str(), "Array.replace" | "#graph.replace")
            && let [Take(xs), index, _] = i.args.as_slice()
        {
            self.0.insert(*xs, index.reg());
        }
    }
}

impl FunctionIr {
    pub(crate) fn overwritten_elements(&self) -> Result<Set<Reg>> {
        let mut moves = Set::new();
        let mut entry = vec![Overwrites::default(); self.blocks.len()];
        for id in order(self)?.into_iter().rev() {
            let block = &self.blocks[id];
            let mut next = Overwrites::outgoing(&block.end, &entry);
            for i in block.code.iter().rev() {
                next.visit(i, &mut moves);
            }
            for p in &block.params {
                next.0.remove(p);
            }
            entry[id] = next;
        }
        Ok(moves)
    }
}
