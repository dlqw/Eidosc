use super::*;
impl Op {
    /// A checked scalar lookup returns a view into its first operand.
    /// It can inherit an outer borrow, unlike a fresh array or text slice.
    pub(crate) fn reads_element(&self) -> bool {
        matches!(self, Self::Direct(c) if matches!(c.name.as_str(), "get" | "Array.get" | "#graph.atIndex"))
    }

    /// The caller owns the inputs. A result that outlives its source must
    /// acquire its own references before the caller releases the input.
    pub(crate) fn borrows_inputs(&self) -> bool {
        match self {
            op if op.reads_element() => true,
            Self::Project(..)
            | Self::Quantify
            | Self::Instantiate
            | Self::Binary(_)
            | Self::TypeName => true,
            Self::Direct(c) => matches!(
                c.name.as_str(),
                "print"
                    | "println"
                    | "show"
                    | "parseInt"
                    | "TimeZone.resolve"
                    | "Locale.resolve"
                    | "Locale.render"
                    | "Locale.category"
                    | "Net.request"
                    | "Compression.run"
                    | "Unicode.transform"
                    | "Unicode.graphemes"
                    | "Json.parseF32"
                    | "Json.parseF64"
                    | "Int.parse"
                    | "Int.fromBytesLE"
                    | "Int.fromBytesBE"
                    | "Text.byteLength"
                    | "Text.scalarCount"
                    | "Text.slice"
                    | "Text.startsWith"
                    | "Text.endsWith"
                    | "Text.contains"
                    | "Text.join"
                    | "Text.replace"
                    | "Text.split"
                    | "Text.lines"
                    | "Text.trim"
                    | "File.tryWriteText"
                    | "File.tryWriteBytes"
                    | "File.tryReadText"
                    | "File.tryReadBytes"
                    | "File.writeText"
                    | "File.readText"
                    | "File.readBytes"
                    | "File.writeBytes"
                    | "Console.writeBytes"
                    | "Console.errorBytes"
                    | "Async.word"
                    | "Async.park"
                    | "len"
                    | "Array.size"
                    | "load"
                    | "#graph.size"
            ),
            _ => false,
        }
    }
}
use Operand::{Dup, Take};

type Live = Set<Reg>;

pub(super) fn order(f: &FunctionIr) -> Result<Vec<Label>> {
    let mut indegree = vec![0; f.blocks.len()];
    fn successors(b: &Block) -> impl Iterator<Item = Label> + '_ {
        b.end.successors().map(|edge| edge.target)
    }
    for block in &f.blocks {
        for target in successors(block) {
            *indegree
                .get_mut(target)
                .ok_or_else(|| invalid(f.at, "invalid branch target"))? += 1;
        }
    }
    let mut ready: Vec<_> = (0..indegree.len()).filter(|&i| indegree[i] == 0).collect();
    let mut order = vec![];
    while let Some(i) = ready.pop() {
        order.push(i);
        for target in successors(&f.blocks[i]) {
            indegree[target] -= 1;
            if indegree[target] == 0 {
                ready.push(target)
            }
        }
    }
    if order.len() != f.blocks.len() {
        return Err(invalid(f.at, "unexpected intra-function cycle"));
    }
    Ok(order)
}

fn consume(live: &mut Live, x: &mut Operand) {
    let r = x.reg();
    *x = if live.insert(r) { Take(r) } else { Dup(r) };
}
fn incoming(edge: &mut Edge, needs: &[Live]) -> Live {
    let mut live = needs[edge.target].clone();
    for arg in edge.args.iter_mut().rev() {
        consume(&mut live, arg)
    }
    live
}
fn outgoing(end: &mut End, needs: &[Live]) -> Live {
    match end {
        End::Return(r) => Live::from([r.reg()]),
        End::Jump(edge) => incoming(edge, needs),
        End::Branch(_, x, a, b) => {
            let mut yes = incoming(a, needs);
            let no = incoming(b, needs);
            a.drops = no.difference(&yes).copied().collect();
            b.drops = yes.difference(&no).copied().collect();
            yes.extend(no);
            consume(&mut yes, x);
            yes
        }
        _ => Live::new(),
    }
}

mod overwrite;
mod reuse;

pub(super) fn schedule(f: &mut FunctionIr, w: &World, allow_reuse: bool) -> Result<()> {
    let mut needs = vec![Live::new(); f.blocks.len()];
    let order = order(f)?;
    let matches = allow_reuse.then(|| reuse::matched(f, w, &order));
    for id in order.into_iter().rev() {
        let b = &mut f.blocks[id];
        let mut live = outgoing(&mut b.end, &needs);
        if let Some(matches) = &matches {
            reuse::assign(&mut b.code, &f.types, w, &matches[id], &live);
        }
        // A binding after the last use must not resurrect a released value
        // in debug info. Reuse the same path-sensitive set as ownership.
        let mut retain_live = |pos, live: &Live| {
            if let Some(vars) = f.bindings.get_mut(&(id, pos)) {
                vars.retain(|v| live.contains(&v.reg));
            }
        };
        retain_live(b.code.len(), &live);
        for (pos, inst) in b.code.iter_mut().enumerate().rev() {
            inst.unused = !live.remove(&inst.dst);
            if let Op::Construct { reuse: Some(r), .. } = &mut inst.op {
                consume(&mut live, r)
            }
            for arg in inst.args.iter_mut().rev() {
                consume(&mut live, arg)
            }
            retain_live(pos, &live);
        }
        for &p in &b.params {
            if !live.remove(&p) {
                b.discard.push(p)
            }
        }
        needs[id] = live;
    }
    if !needs[0].is_empty() {
        return Err(invalid(f.at, "unbound register at entry"));
    }
    Ok(())
}
