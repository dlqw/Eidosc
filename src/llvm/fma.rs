//! LLVM may lower llvm.fma to a libm call even in a standalone object.
//! Keep the software fallback internal, including scalarized vector lanes.
use super::*;

impl Backend<'_> {
    pub(super) fn fused_multiply_add(
        &mut self,
        input: &Ty,
        repr: &str,
        at: usize,
    ) -> Result<String> {
        let name = format!("ed.fma.{}", self.memory_id(input));
        if !self.symbols.insert(name.clone()) {
            return Ok(name);
        }
        if let Some((ty, width)) = input.vector_shape() {
            let scalar = layout::ty(self.world, &ty, at)?;
            let lane = self.fused_multiply_add(&ty, &scalar, at)?;
            writeln!(
                self.output,
                r#"define internal {repr} @{name}({repr} %x, {repr} %y, {repr} %z) {{
entry:
  br label %loop
loop:
  %i = phi i32 [ 0, %entry ], [ %next, %loop ]
  %values = phi {repr} [ poison, %entry ], [ %result, %loop ]
  %a = extractelement {repr} %x, i32 %i
  %b = extractelement {repr} %y, i32 %i
  %c = extractelement {repr} %z, i32 %i
  %r = call {scalar} @{lane}({scalar} %a, {scalar} %b, {scalar} %c)
  %result = insertelement {repr} %values, {scalar} %r, i32 %i
  %next = add i32 %i, 1
  %done = icmp eq i32 %next, {width}
  br i1 %done, label %exit, label %loop
exit:
  ret {repr} %result
}}"#
            )
            .unwrap();
            return Ok(name);
        }
        if self.symbols.insert("ed.fma.finite".into()) {
            self.intrinsic("llvm.ctlz.i128", "i128", "i128, i1 immarg");
            self.output.push_str(include_str!("fma.ll"));
            self.output.push('\n');
        }
        let (bits, frac, bias) = if input.root() == "f32" {
            (32, 23, 127)
        } else {
            (64, 52, 1023)
        };
        let sign = 1u64 << (bits - 1);
        let inf = (2 * bias + 1u64) << frac;
        let mask = sign - 1;
        writeln!(
            self.output,
            "define internal {repr} @{name}({repr} %x, {repr} %y, {repr} %z) {{\nentry:"
        )
        .unwrap();
        for var in ["x", "y", "z"] {
            if bits == 32 {
                writeln!(self.output,"  %{var}32 = bitcast float %{var} to i32\n  %{var}64 = zext i32 %{var}32 to i64").unwrap();
            } else {
                writeln!(self.output, "  %{var}64 = bitcast double %{var} to i64").unwrap();
            }
            writeln!(self.output,"  %{var}a = and i64 %{var}64, {mask}\n  %{var}special = icmp uge i64 %{var}a, {inf}").unwrap();
        }
        // A finite product cannot cancel an infinite addend, even if
        // rounding the product alone would have overflowed.
        writeln!(self.output, r#"  %zx = icmp eq i64 %xa, 0
  %zy = icmp eq i64 %ya, 0
  %zero = or i1 %zx, %zy
  %special = or i1 %xspecial, %yspecial
  %simple = or i1 %zero, %special
  br i1 %simple, label %ordinary, label %addend
ordinary:
  %p = fmul {repr} %x, %y
  %v = fadd {repr} %p, %z
  ret {repr} %v
addend:
  br i1 %zspecial, label %nonfinite, label %compute
nonfinite:
  %quiet = fadd {repr} %z, 0.0
  ret {repr} %quiet
compute:
  %raw = call i64 @ed.fma.finite(i64 %x64, i64 %y64, i64 %z64, i64 {frac}, i32 {bias}, i64 {sign}, i64 {inf})"#).unwrap();
        if bits == 32 {
            self.output
                .push_str("  %word = trunc i64 %raw to i32\n  %r = bitcast i32 %word to float\n");
        } else {
            self.output.push_str("  %r = bitcast i64 %raw to double\n");
        }
        writeln!(self.output, "  ret {repr} %r\n}}").unwrap();
        Ok(name)
    }
}
