//! Normalize application spines. Lowering stops at each saturated body
//! and evaluates the next argument only after that body has returned.
use crate::{ast::*, world::*};

pub fn optimize(w: &mut World) -> Result<()> {
    for f in w.functions.values_mut() {
        if let Body::Arms(arms) = &mut f.body {
            for arm in arms {
                for e in arm.guard.iter_mut().chain([&mut arm.body]) {
                    flatten(e)?;
                }
            }
        }
    }
    Ok(())
}

fn flatten(e: &mut Expr) -> Result<()> {
    crate::recurse(|| e.visit_mut(&mut flatten))?;
    if let Node::Call(f, args) = &mut e.node {
        while let Node::Call(callee, earlier) = &mut f.node {
            earlier.append(args);
            *args = std::mem::take(earlier);
            *f = callee.clone();
        }
    }
    Ok(())
}
