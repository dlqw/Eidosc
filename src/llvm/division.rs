//! Check all divisors before emitting an integer division or remainder.
//! A single invalid lane traps, so no LLVM poison can escape the operation.
use super::*;

impl Backend<'_> {
    /// LLVM can lower frem to libm even for a freestanding target. Grow the
    /// magnitude of the divisor by exact powers of two, then subtract in
    /// descending order. At every subtraction that is kept, the operands
    /// differ by at most a factor of two. No rounded quotient is needed.
    pub(super) fn float_remainder(&mut self, t: &Ty, repr: &str, at: usize) -> Result<String> {
        let name = format!("ed.frem.{}", self.memory_id(t));
        if !self.symbols.insert(name.clone()) {
            return Ok(name);
        }
        if t.root() == "Simd" {
            let parts = t.parts().1;
            let scalar = layout::ty(self.world, parts[0], at)?;
            let lane = self.float_remainder(parts[0], &scalar, at)?;
            let width = parts[1].root();
            writeln!(
                self.output,
                r#"define internal {repr} @{name}({repr} %x, {repr} %y) {{
entry:
  br label %loop
loop:
  %i = phi i32 [ 0, %entry ], [ %next, %loop ]
  %values = phi {repr} [ poison, %entry ], [ %result, %loop ]
  %a = extractelement {repr} %x, i32 %i
  %b = extractelement {repr} %y, i32 %i
  %r = call {scalar} @{lane}({scalar} %a, {scalar} %b)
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
        writeln!(
            self.output,
            r#"define internal {repr} @{name}({repr} %x, {repr} %y) {{
entry:
  %neg = fcmp olt {repr} %x, 0.0
  %minus.x = fneg {repr} %x
  %a = select i1 %neg, {repr} %minus.x, {repr} %x
  %neg.y = fcmp olt {repr} %y, 0.0
  %minus.y = fneg {repr} %y
  %b = select i1 %neg.y, {repr} %minus.y, {repr} %y
  %bad.x = fcmp uge {repr} %a, 0x7FF0000000000000
  %bad.y = fcmp ueq {repr} %b, 0.0
  %bad = or i1 %bad.x, %bad.y
  br i1 %bad, label %invalid, label %compare
invalid:
  ret {repr} 0x7FF8000000000000
compare:
  %small = fcmp olt {repr} %a, %b
  br i1 %small, label %original, label %grow
original:
  ret {repr} %x
grow:
  %unit = phi {repr} [ %b, %compare ], [ %double, %larger ]
  %room = fsub {repr} %a, %unit
  %fits = fcmp oge {repr} %room, %unit
  br i1 %fits, label %larger, label %reduce
larger:
  %double = fadd {repr} %unit, %unit
  br label %grow
reduce:
  %left = phi {repr} [ %a, %grow ], [ %rest, %smaller ]
  %part = phi {repr} [ %unit, %grow ], [ %half, %smaller ]
  %enough = fcmp oge {repr} %left, %part
  %diff = fsub {repr} %left, %part
  %rest = select i1 %enough, {repr} %diff, {repr} %left
  %last = fcmp oeq {repr} %part, %b
  br i1 %last, label %exit, label %smaller
smaller:
  %half = fmul {repr} %part, 0.5
  br label %reduce
exit:
  %minus = fneg {repr} %rest
  %result = select i1 %neg, {repr} %minus, {repr} %rest
  ret {repr} %result
}}"#
        )
        .unwrap();
        Ok(name)
    }

    pub(super) fn checked_division(
        &mut self,
        op: &str,
        t: &Ty,
        repr: &str,
        at: usize,
    ) -> Result<String> {
        let (element, width) = if t.root() == "Simd" {
            let parts = t.parts().1;
            (parts[0], Some(parts[1].root()))
        } else {
            (t, None)
        };
        let sign = if element.root().starts_with('i') {
            "s"
        } else {
            "u"
        };
        let kind = if op == "/" { "div" } else { "rem" };
        let name = format!("checked.{sign}{kind}.{}", self.memory_id(t));
        if !self.symbols.insert(name.clone()) {
            return Ok(name);
        }
        self.symbols.insert("host.abort".into());
        let mask = width.map_or_else(|| "i1".into(), |w| format!("<{w} x i1>"));
        let mut body = format!(
            "define internal {repr} @{name}({repr} %x, {repr} %y) {{\n  %zero = icmp eq {repr} %y, zeroinitializer\n"
        );
        let mut bad = "%zero";
        if sign == "s" {
            let scalar = layout::ty(self.world, element, at)?;
            let min = crate::numeric::Integer::of(element)
                .ok_or_else(|| unsupported(at, "expected an integer"))?
                .bounds()
                .0;
            let constant = |n: num_bigint::BigInt| {
                width.map_or_else(|| n.to_string(), |_| format!("splat ({scalar} {n})"))
            };
            writeln!(body,"  %min = icmp eq {repr} %x, {}\n  %minus = icmp eq {repr} %y, {}\n  %overflow = and {mask} %min, %minus\n  %bad = or {mask} %zero, %overflow",constant(min),constant((-1).into())).unwrap();
            bad = "%bad";
        }
        if let Some(w) = width {
            let reduce = format!("llvm.vector.reduce.or.v{w}i1");
            if self.symbols.insert(reduce.clone()) {
                writeln!(self.output, "declare i1 @{reduce}({mask})").unwrap();
            }
            writeln!(body, "  %any = call i1 @{reduce}({mask} {bad})").unwrap();
            bad = "%any";
        }
        writeln!(body,"  br i1 {bad}, label %error, label %ok\nerror:\n  call void @host.abort()\n  unreachable\nok:\n  %q = {sign}{kind} {repr} %x, %y\n  ret {repr} %q\n}}").unwrap();
        self.output.push_str(&body);
        Ok(name)
    }
}
