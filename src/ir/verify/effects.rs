//! Recompute the effects of each application from the arrows it crosses.
//! Captures of a lifted body are environment fields, not extra arrows.
use super::*;
use crate::effects::Effects;

fn crossed(mut sig: &Ty, count: usize, at: usize) -> Result<Effects> {
    let mut result = Effects::default();
    for _ in 0..count {
        let Ty::Fn(_, fx, out) = sig else {
            return Err(invalid(at, "application exceeds arrow count"));
        };
        result.add(fx);
        sig = out;
    }
    Ok(result)
}

pub(super) fn permitted(f: &FunctionIr) -> Result<Effects> {
    let Some(prefix) = f.arity.checked_sub(1) else {
        return Err(invalid(f.at, "missing unit argument"));
    };
    if crossed(&f.signature, prefix, f.at)?.term() != Ty::pure() {
        return Err(invalid(f.at, "effect before function body saturation"));
    }
    crossed(&f.signature, f.arity, f.at)
}

pub(super) fn check(allowed: &Effects, f: &FunctionIr, m: &Module, i: &Instruction) -> Result<()> {
    let actual = match &i.op {
        Op::Apply => crossed(&f.types[i.args[0].reg()], 1, i.at)?,
        Op::Invoke(name) => permitted(&m.bodies[name])?,
        Op::Direct(c) | Op::Partial(c) => crossed(&c.signature, i.args.len(), i.at)?,
        _ => return Ok(()),
    };
    if !actual.subset(allowed) {
        return Err(invalid(
            i.at,
            format!(
                "call effects {} exceed body effects {}",
                actual.term(),
                allowed.term()
            ),
        ));
    }
    Ok(())
}
