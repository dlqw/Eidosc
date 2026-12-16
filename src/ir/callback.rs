//! Keep a closure environment by value when every reachable use
//! supplies all remaining arguments in a supported collection loop.
use super::*;

pub(crate) struct LoopCallback<'a> {
    pub symbol: &'a str,
    pub remaining: usize,
    pub definition: &'a Instruction,
    pub consumers: Vec<&'a Instruction>,
}

impl Instruction {
    pub(crate) fn scalar_list_fold(&self) -> bool {
        let Op::Direct(c) = &self.op else {
            return false;
        };
        if c.name != "List.foldLeft" || self.args.len() != 3 {
            return false;
        }
        let (args, _) = c.signature.split(3);
        let scalar = |t: &Ty| {
            crate::numeric::Integer::of(t).is_some() || matches!(t.root(), "f32" | "f64" | "bool")
        };
        scalar(&args[1]) && args[2].parts().1.first().is_some_and(|t| scalar(t))
    }
    pub(crate) fn standard_list_map(&self) -> bool {
        let Op::Direct(c) = &self.op else {
            return false;
        };
        self.args.len() == 2
            && matches!(c.name.as_str(), "map" | "mapEffect")
            && matches!(c.evidence, Evidence::Static(_))
            && c.signature.split(2).1.root() == "List"
    }
}

fn loop_arity(w: &World, i: &Instruction, slot: usize) -> Option<usize> {
    let Op::Direct(c) = &i.op else { return None };
    if slot == 0 && i.scalar_list_fold() {
        return Some(2);
    }
    if slot == 0 && i.standard_list_map() {
        return Some(1);
    }
    if slot == 0
        && c.name == "map"
        && i.args.len() == 2
        && matches!(&c.evidence, Evidence::Static(n) if n == "#map_array")
    {
        return Some(1);
    }
    if !matches!(w.names.get(&c.name)?.origin, Origin::Builtin) {
        return None;
    }
    match (c.name.as_str(), i.args.len(), slot) {
        ("filter", 2, 0) | ("#map.range" | "#filter.range", 3, 0) => Some(1),
        ("fold", 3, 0) | ("#fold.range", 4, 0) | ("File.foldBytes" | "File.tryFoldBytes", 4, 2) => {
            Some(2)
        }
        _ => None,
    }
}

impl<'a> LoopCallback<'a> {
    fn candidate(w: &World, m: &Module, def: &'a Instruction) -> Option<Self> {
        let (symbol, remaining) = match &def.op {
            Op::Closure(n) => (n.as_str(), m.bodies[n].arity),
            Op::Partial(c) => {
                let key = c.static_target()?;
                let sym = w.names.get(key)?;
                if !matches!(
                    sym.origin,
                    Origin::Function | Origin::Builtin | Origin::Constructor(_)
                ) {
                    return None;
                }
                (key, sym.arity.checked_sub(def.args.len())?)
            }
            _ => return None,
        };
        Some(Self {
            symbol,
            remaining,
            definition: def,
            consumers: vec![],
        })
    }
}

impl FunctionIr {
    pub(crate) fn loop_callbacks(&self, w: &World, m: &Module) -> Vec<LoopCallback<'_>> {
        self.loop_callbacks_from(w, m, self.blocks.iter().flat_map(|b| &b.code))
    }

    pub(super) fn loop_callbacks_from<'a>(
        &'a self,
        w: &World,
        m: &Module,
        definitions: impl Iterator<Item = &'a Instruction>,
    ) -> Vec<LoopCallback<'a>> {
        let mut candidates = definitions
            .filter_map(|i| LoopCallback::candidate(w, m, i).map(|plan| (i.dst, plan)))
            .collect::<Map<_, _>>();
        for block in &self.blocks {
            if candidates.is_empty() {
                break;
            }
            for i in &block.code {
                for (k, arg) in i.args.iter().enumerate() {
                    let r = arg.reg();
                    let Some(plan) = candidates.get_mut(&r) else {
                        continue;
                    };
                    if loop_arity(w, i, k) == Some(plan.remaining) {
                        plan.consumers.push(i);
                    } else {
                        candidates.remove(&r);
                    }
                }
            }
            // Drops on an untaken path own the same by-value fields.
            // Crossing an edge *as an argument* would require changing the
            // target's ABI, so that remains an escaping use.
            let mut escape = |v: &Operand| {
                candidates.remove(&v.reg());
            };
            match &block.end {
                End::Return(v) => escape(v),
                End::Jump(e) => e.args.iter().for_each(escape),
                End::Branch(_, v, a, b) => {
                    escape(v);
                    a.args.iter().chain(&b.args).for_each(escape);
                }
                _ => {}
            }
        }
        candidates
            .into_values()
            .filter(|p| !p.consumers.is_empty())
            .collect()
    }
}
