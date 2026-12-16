use super::*;
use crate::numeric::{Numeric, Op};
use Value::*;

fn compute(op: Numeric, x: &Value, y: &Value, z: Option<&Value>, at: usize) -> Flow<Option<Value>> {
    Ok(match (op, x, y, z) {
        (Numeric::Fma, Single(x), Single(y), Some(Single(z))) => Some(Single(x.mul_add(*y, *z))),
        (Numeric::Fma, Real(x), Real(y), Some(Real(z))) => Some(Real(x.mul_add(*y, *z))),
        (Numeric::Checked(kind) | Numeric::Saturating(kind), Int(x, int), Int(y, _), None) => {
            let (min, max) = int.small_bounds();
            // A u64 product can exceed i128::MAX. Saturating at that
            // intermediate bound still preserves the final overflow decision.
            let value = match kind {
                Op::Add => x + y,
                Op::Sub => x - y,
                Op::Mul => x.saturating_mul(*y),
            };
            if op.checked() && !(min..=max).contains(&value) {
                None
            } else {
                Some(Int(value.clamp(min, max), *int))
            }
        }
        (Numeric::Checked(kind) | Numeric::Saturating(kind), Wide(x, int), Wide(y, _), None) => {
            let (min, max) = int.bounds();
            let value = match kind {
                Op::Add => x + y,
                Op::Sub => x - y,
                Op::Mul => x * y,
            };
            if op.checked() && (value < min || value > max) {
                None
            } else {
                Some(Wide(value.clamp(min, max), *int))
            }
        }
        _ => return Err(fault(at, "invalid arithmetic operands")),
    })
}

pub(super) fn evaluate(op: Numeric, args: &[Value], out: &Ty, at: usize) -> Flow<Value> {
    let t = if op.checked() { out.parts().1[0] } else { out };
    let result = if let Some((_, width)) = t.vector_shape() {
        let lanes = args
            .iter()
            .map(|arg| match arg {
                Vector(xs) if xs.len() == width => Ok(xs),
                _ => Err(fault(at, "mismatched vector operands")),
            })
            .collect::<Flow<Vec<_>>>()?;
        let mut values = Vec::with_capacity(width);
        for i in 0..width {
            let Some(value) = compute(
                op,
                &lanes[0][i],
                &lanes[1][i],
                lanes.get(2).map(|z| &z[i]),
                at,
            )?
            else {
                return Ok(Value::tag("None", vec![]));
            };
            values.push(value);
        }
        Some(Vector(values))
    } else {
        compute(op, &args[0], &args[1], args.get(2), at)?
    };
    if op.checked() {
        Ok(builtins::optional(result))
    } else {
        result.ok_or_else(|| fault(at, "missing arithmetic result"))
    }
}
