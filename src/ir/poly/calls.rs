//! A demanded parameter links the caller's operand to a callee register.
//! Several applications may share a frame, but captures also depend on
//! their enclosing specialization.
use super::*;

pub(super) type Key = (String, Ty, Vec<Ty>);

impl<'a> Demands<'a> {
    fn frame_for(
        &mut self,
        b: &Context<'a>,
        frame: usize,
        callee: &'a FunctionIr,
        key: Key,
        capture: bool,
        at: usize,
    ) -> Result<usize> {
        if let Some(&found) = self.frames.get(&key) {
            return Ok(found);
        }
        let (name, sig, params) = &key;
        let next = self.jobs.len();
        sig.check_instantiation(name, at)?;
        if capture {
            for t in params {
                t.check_instantiation(name, at)?;
            }
        }
        let mut solver = if capture {
            self.jobs[frame].solver.clone()
        } else {
            b.world.solver.isolated()
        };
        let suffix = if capture {
            let source = solver.resolve(&callee.signature);
            let (logical, suffix) = crate::representation::logical_entry(&source, sig);
            solver.accept(&logical, &source, at)?;
            suffix.map(|(key, slots)| (solver.resolve(&key), slots))
        } else {
            solver.unify(&callee.signature, sig, at)?;
            None
        };
        let layouts = self.jobs[frame]
            .layouts
            .iter()
            .filter(|(ty, _)| sig.contains(ty))
            .map(|(t, &node)| (t.clone(), node))
            .collect();
        self.frames.insert(key, next);
        self.jobs.push(Frame {
            module: b.module,
            body: callee,
            solver,
            layouts,
        });
        if let Some((key, slots)) = suffix {
            let node = self.field_node(next, &key);
            self.uses.entry(node).or_default().extend(slots);
        }
        Ok(next)
    }

    pub(super) fn bind(
        &mut self,
        b: &Context<'a>,
        frame: usize,
        i: &Instruction,
        name: &str,
        sig: Ty,
        params: Vec<Ty>,
    ) -> Result<()> {
        let capture = matches!(i.op, Op::Closure(_));
        let forwards = matches!(i.op, Op::Direct(_)) && self.uses.contains_key(&(frame, i.dst));
        if forwards && name == "trace" {
            self.link((frame, i.args[0].reg()), (frame, i.dst));
            return Ok(());
        }
        let result = sig.split(i.args.len()).1;
        let relevant = |(index, t): (usize, &Ty)| {
            if capture {
                let child = &b.module.bodies[name];
                return child.schemes.contains(&child.blocks[0].params[index])
                    || matches!(t, Ty::Forall(..));
            }
            matches!(t, Ty::Forall(..))
                || forwards && *t == result && matches!(t, Ty::Fn(..)) && !t.vars().is_empty()
        };
        if !params.iter().enumerate().any(relevant) {
            return Ok(());
        }
        let callee = b
            .module
            .bodies
            .get(name)
            .ok_or_else(|| unsupported(i.at, "indirect quantified parameter"))?;
        let key = (name.to_owned(), sig.clone(), params.clone());
        let child = self.frame_for(b, frame, callee, key, capture, i.at)?;
        if forwards {
            // The consumer selects the return table. Follow that demand back
            // through every return, including identity and forwarding wrappers.
            for block in &callee.blocks {
                if let End::Return(v) = block.end {
                    self.link((child, v.reg()), (frame, i.dst));
                }
            }
        }
        for (index, p) in params.iter().enumerate() {
            if !relevant((index, p)) {
                continue;
            }
            let formal = *callee.blocks[0]
                .params
                .get(index)
                .ok_or_else(|| unsupported(i.at, "invalid quantified parameter position"))?;
            if capture && !matches!(p, Ty::Fn(..) | Ty::Forall(..)) {
                self.share_data(b.world, frame, child, p)?;
                continue;
            }
            let target = (child, formal);
            self.link((frame, i.args[index].reg()), target);
            if frame == 0 {
                self.inputs
                    .insert((i.dst, index, capture.then(|| sig.clone())), target);
            }
        }
        Ok(())
    }
}
