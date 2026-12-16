//! Discover finite recursive applications at the logical IR level. A
//! closure can capture a producer from a different frame and an explicitly
//! quantified value can cross multiple functions before it is opened.
use super::*;
use crate::representation::{Constructors, InstanceShape};

impl Module {
    pub(crate) fn instance_shape(
        &self,
        w: &LayoutContext<'_>,
        from: &Ty,
        to: &Ty,
        at: usize,
    ) -> Result<InstanceShape> {
        let shape = InstanceShape::analyze(w, from, to, at)?;
        if !shape.deferred {
            return Ok(shape);
        }
        let constructors = self
            .producers
            .get_or_init(|| self.producers(&w.layouts()))
            .as_ref()
            .map_err(Clone::clone)?;
        InstanceShape::observed(w, from, to, at, Some(constructors))
    }

    fn producers(&self, w: &LayoutContext<'_>) -> Result<Constructors> {
        let mut result = Constructors::default();
        let mut edges = vec![];
        for body in self.bodies.values() {
            for i in body.blocks.iter().flat_map(|b| &b.code) {
                let output = &body.types[i.dst];
                match &i.op {
                    Op::Construct { tag, .. } if !i.args.is_empty() => {
                        register(w, &mut result, output, tag);
                    }
                    Op::Instantiate | Op::Quantify => {
                        let source = &body.types[i.args[0].reg()];
                        if matches!(i.op, Op::Quantify) || !output.vars().is_empty() {
                            edges.push((opened(source), opened(output), i.at));
                        }
                    }
                    Op::Direct(c) | Op::Partial(c) => {
                        let Some(name) = c.static_target() else {
                            continue;
                        };
                        if let Some(child) = self.bodies.get(name) {
                            let ty = c.signature.split(child.arity).1;
                            if !ty.vars().is_empty() {
                                edges.push((opened(&child.result), opened(&ty), i.at));
                            }
                        } else if let Some(Symbol {
                            origin: Origin::Constructor(_),
                            arity,
                            ..
                        }) = w.names.get(name)
                        {
                            register(w, &mut result, &c.signature.split(*arity).1, name);
                        }
                    }
                    Op::Invoke(name) if !output.vars().is_empty() => {
                        edges.push((opened(&self.bodies[name].result), opened(output), i.at));
                    }
                    _ => {}
                }
            }
        }
        result.propagate(w, edges.into_iter())?;
        Ok(result)
    }
}

// Use a common logical type for the introduction and elimination of the
// same universal. Its bound parameters must be independent of spelling.
fn opened(t: &Ty) -> Ty {
    match t.canonical_binders() {
        Ty::Forall(_, body) => *body,
        ty => ty,
    }
}

fn register(w: &World, result: &mut Constructors, ty: &Ty, name: &str) {
    if let Some(data) = w.data.get(ty.root())
        && data.recursive
        && !ty.vars().is_empty()
        && let Some(tag) = data
            .variants
            .iter()
            .position(|(tag, _)| name.strip_prefix(&data.head.module) == Some(tag))
    {
        result.register(ty, tag);
    }
}
