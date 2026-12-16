use super::{
    builtins::{byte_array, optional},
    *,
};
use crate::numeric::{Integer, Scalar};
use Value::*;
use num_bigint::{BigInt, Sign};

fn read(value: &Value, at: usize) -> Flow<(BigInt, Integer)> {
    match value {
        Int(v, w) => Ok((BigInt::from(*v), *w)),
        Wide(v, w) => Ok((v.clone(), *w)),
        _ => Err(fault(at, "expected a scalar integer")),
    }
}

fn make(w: Integer, v: BigInt) -> Value {
    if w.bits > 64 {
        Wide(v, w)
    } else {
        Int(v.try_into().expect("bounded to 64 bits"), w)
    }
}

impl Machine<'_> {
    pub(super) fn scalar(
        &mut self,
        op: Scalar,
        args: &[Value],
        out: &Ty,
        at: usize,
    ) -> Flow<Value> {
        use Scalar::*;
        let target =
            || Integer::of(op.result(out)).ok_or_else(|| fault(at, "missing scalar output type"));
        match op {
            Parse => {
                let w = target()?;
                let Text(s) = &args[0] else {
                    return Err(fault(at, "expected text"));
                };
                let error = |name, index: Option<usize>| {
                    let fields = index
                        .map(|i| Int(i as i128, Integer::USIZE))
                        .into_iter()
                        .collect();
                    Ok(Value::tag("Err", vec![Value::tag(name, fields)]))
                };
                let (negative, start) = match s.as_bytes().first() {
                    None => return error("Int.EmptyInput", None),
                    Some(b'-') if !w.signed => return error("Int.NegativeUnsigned", None),
                    Some(b'-') => (true, 1),
                    Some(b'+') => (false, 1),
                    _ => (false, 0),
                };
                if s.len() == start {
                    return error("Int.InvalidDigit", Some(start));
                }
                let (lo, hi) = w.bounds();
                let limit = if negative { -lo } else { hi };
                let mut n = BigInt::from(0);
                for (i, c) in s.bytes().enumerate().skip(start) {
                    self.step_budget(at, 1)?;
                    if !c.is_ascii_digit() {
                        return error("Int.InvalidDigit", Some(i));
                    }
                    n *= 10u32;
                    n += c - b'0';
                    if n > limit {
                        return error("Int.Overflow", Some(i));
                    }
                }
                Ok(Value::tag(
                    "Ok",
                    vec![make(w, if negative { -n } else { n })],
                ))
            }
            Min | Max => {
                let w = target()?;
                let (min, max) = w.bounds();
                Ok(make(w, if op == Min { min } else { max }))
            }
            Width => {
                let (_, w) = read(&args[0], at)?;
                Ok(Int(i128::from(w.bits), Integer::USIZE))
            }
            Checked | Wrap | Saturate => {
                let w = target()?;
                let (x, _) = read(&args[0], at)?;
                let (low, high) = w.bounds();
                Ok(match op {
                    Checked => optional((low <= x && x <= high).then(|| make(w, x))),
                    Wrap => make(w, w.wrap(x)),
                    _ => make(w, x.clamp(low, high)),
                })
            }
            FromLe | FromBe => {
                let w = target()?;
                let Array(xs) = &args[0] else {
                    return Err(fault(at, "expected bytes"));
                };
                if xs.len() != w.bits.div_ceil(8) as usize {
                    return Ok(optional(None));
                }
                self.step_budget(at, xs.len())?;
                let bytes = text::bytes_of(xs, at)?;
                let x = if op == FromLe {
                    BigInt::from_bytes_le(Sign::Plus, &bytes)
                } else {
                    BigInt::from_bytes_be(Sign::Plus, &bytes)
                };
                Ok(optional(
                    (x.bits() <= u64::from(w.bits)).then(|| make(w, w.wrap(x))),
                ))
            }
            ToLe | ToBe => {
                let (x, w) = read(&args[0], at)?;
                let len = w.bits.div_ceil(8) as usize;
                self.step_budget(at, len)?;
                let mut bytes = (x & ((BigInt::from(1) << w.bits) - 1u32)).to_bytes_le().1;
                bytes.resize(len, 0);
                if op == ToBe {
                    bytes.reverse();
                }
                Ok(byte_array(bytes))
            }
            And | Or | Xor | Not | Shl | Shr => {
                let (x, w) = read(&args[0], at)?;
                let v = match op {
                    And => x & read(&args[1], at)?.0,
                    Or => x | read(&args[1], at)?.0,
                    Xor => x ^ read(&args[1], at)?.0,
                    Not => !x,
                    Shl | Shr => {
                        let Int(n, _) = args[1] else {
                            return Err(fault(at, "expected shift count"));
                        };
                        let count = n.min(i128::from(w.bits)) as u32;
                        if op == Shl { x << count } else { x >> count }
                    }
                    _ => unreachable!(),
                };
                Ok(make(w, w.wrap(v)))
            }
        }
    }
}
