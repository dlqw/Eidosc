//! Check all divisors before emitting an integer division or remainder.
//! A single invalid lane traps, so no LLVM poison can escape the operation.
use super::*;

impl Backend<'_> {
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
            let bits = scalar
                .strip_prefix('i')
                .and_then(|x| x.parse::<u32>().ok())
                .ok_or_else(|| unsupported(at, "expected an integer"))?;
            let min = -(1_i128 << (bits - 1));
            let constant =
                |n: i128| width.map_or_else(|| n.to_string(), |_| format!("splat ({scalar} {n})"));
            writeln!(body,"  %min = icmp eq {repr} %x, {}\n  %minus = icmp eq {repr} %y, {}\n  %overflow = and {mask} %min, %minus\n  %bad = or {mask} %zero, %overflow",constant(min),constant(-1)).unwrap();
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
