use super::*;
use crate::numeric::{Integer, Scalar};

impl Native<'_> {
    pub(super) fn scalar(
        &mut self,
        op: Scalar,
        inputs: &[Ty],
        args: &[String],
        out: &Ty,
        at: usize,
    ) -> Result<String> {
        use Scalar::*;
        let arg = &inputs[0];
        let target = op.result(out);
        let input = self.rust_ty(arg);
        let output = self.rust_ty(target);
        let domain = |ty: &Ty| {
            Integer::of(ty).ok_or_else(|| {
                Error::new("E600", at, format!("expected a scalar integer, found {ty}"))
            })
        };
        let width = |i: Integer| format!("integer::Width{{bits:{},signed:{}}}", i.bits, i.signed);
        let body = match op {
            Parse => {
                let int = domain(target)?;
                let error = out.parts().1[0];
                let empty = self.variant(error, "Int.EmptyInput").0;
                let digit = self.variant(error, "Int.InvalidDigit").0;
                let over = self.variant(error, "Int.Overflow").0;
                let minus = self.variant(error, "Int.NegativeUnsigned").0;
                format!(
                    "let mut raw=[0u8;{}]; match ({}).parse(x.as_bytes(), &mut raw) {{
                    Ok(())=>Ok(<{output}>::from_le_bytes(raw)),
                    Err(integer::ParseError::EmptyInput)=>Err({empty}()),
                    Err(integer::ParseError::InvalidDigit(i))=>Err({digit}(i)),
                    Err(integer::ParseError::Overflow(i))=>Err({over}(i)),
                    Err(integer::ParseError::NegativeUnsigned)=>Err({minus}())
                }}",
                    int.bits.div_ceil(8),
                    width(int)
                )
            }
            Min | Max => {
                let (min, max) = domain(target)?.bounds();
                let n = if op == Min { min } else { max };
                fixed_literal(target, &n.to_string()).unwrap_or_else(|| format!("({n}{output})"))
            }
            Width => format!("{}usize", domain(arg)?.bits),
            Not if fixed(arg).is_some() => "x.invert()".into(),
            Not => "!x".into(),
            And | Or | Xor => {
                let symbol = if op == And {
                    "&"
                } else if op == Or {
                    "|"
                } else {
                    "^"
                };
                if fixed(arg).is_some() {
                    format!("x.combine(y, |a,b| a {symbol} b)")
                } else {
                    format!("x {symbol} y")
                }
            }
            Shl | Shr => {
                let i = domain(arg)?;
                if fixed(arg).is_some() {
                    format!("x.shift(y,{})", op == Shr)
                } else if op == Shl {
                    format!("if y >= {} {{ 0 }} else {{ x << y }}", i.bits)
                } else {
                    format!("x >> y.min({})", i.bits - 1)
                }
            }
            Wrap | Checked | Saturate => {
                let from = width(domain(arg)?);
                let to = width(domain(target)?);
                let converted = format!("<{output}>::from_le_bytes(raw)");
                let result = if op == Checked {
                    format!("fits.then_some({converted})")
                } else {
                    converted
                };
                format!(
                    "let (raw,fits)=fixed_cast({from},&x.to_le_bytes(),{to},{}); {result}",
                    op == Saturate
                )
            }
            ToLe | ToBe => format!(
                "let mut data=x.to_le_bytes(); {} Arc::new(data.to_vec())",
                if op == ToBe { "data.reverse();" } else { "" }
            ),
            FromLe | FromBe => {
                let bits = domain(target)?.bits;
                let high = if op == FromBe { "0" } else { "data.len()-1" };
                let valid = if bits % 8 == 0 {
                    "true".to_string()
                } else {
                    format!("data[{high}] >> {} == 0", bits % 8)
                };
                let reverse = if op == FromBe { "data.reverse();" } else { "" };
                format!(
                    "match <[u8;{}]>::try_from(x.as_slice()) {{ Ok(mut data) if {valid} => {{ {reverse} Some(<{output}>::from_le_bytes(data)) }}, _ => None }}",
                    bits.div_ceil(8)
                )
            }
        };
        // Preserve effects even when width or bounds are known statically.
        Ok(if inputs.len() == 2 {
            format!(
                "{{let (x,y):({input},{})=({},{});{body}}}",
                self.rust_ty(&inputs[1]),
                args[0],
                args[1]
            )
        } else {
            format!("{{let x:{input}={};{body}}}", args[0])
        })
    }
}
