//! Numeric intrinsics consume their operands exactly once. Vector checked
//! operations return one Option, with None on overflow in any lane.
use super::*;
use crate::numeric::{Integer, Numeric, Op as Arithmetic};

struct Shape {
    repr: String,
    scalar: Ty,
    width: Option<usize>,
}

impl Shape {
    fn new(w: &LayoutContext<'_>, input: &Ty, at: usize) -> Result<Self> {
        let (scalar, width) = input
            .vector_shape()
            .map_or_else(|| (input.clone(), None), |(ty, n)| (ty, Some(n)));
        Ok(Self {
            repr: layout::ty(w, input, at)?,
            scalar,
            width,
        })
    }
    fn suffix(&self, element: &str) -> String {
        self.width
            .map_or_else(|| element.into(), |n| format!("v{n}{element}"))
    }
    fn mask(&self) -> String {
        self.width
            .map_or_else(|| "i1".into(), |n| format!("<{n} x i1>"))
    }
    fn constant(&self, int: Integer, value: num_bigint::BigInt) -> String {
        if self.width.is_some() {
            format!("splat (i{} {value})", int.bits)
        } else {
            value.to_string()
        }
    }
    fn saturate_product(&self, code: &mut String, int: Integer) {
        let (min, max) = int.bounds();
        let repr = &self.repr;
        let mask = self.mask();
        let high = self.constant(int, max);
        let limit = if int.signed {
            let low = self.constant(int, min);
            writeln!(code,"  %sign = xor {repr} %a, %b\n  %negative = icmp slt {repr} %sign, zeroinitializer\n  %limit = select {mask} %negative, {repr} {low}, {repr} {high}").unwrap();
            "%limit"
        } else {
            &high
        };
        writeln!(
            code,
            "  %result = select {mask} %overflow, {repr} {limit}, {repr} %value"
        )
        .unwrap();
    }

    fn checked(
        &self,
        b: &mut Backend<'_>,
        code: &mut String,
        output: &Ty,
        at: usize,
    ) -> Result<()> {
        let repr = &self.repr;
        let out = layout::ty(b.world, output, at)?;
        let tag = layout::tag_index(b.world, output, "Some", at)?;
        let field = tag + 1;
        let none = layout::tag_index(b.world, output, "None", at)?;
        let bad = if let Some(n) = self.width {
            let key = format!("llvm.vector.reduce.or.v{n}i1");
            let mask = self.mask();
            b.intrinsic(&key, "i1", &mask);
            writeln!(code, "  %any = call i1 @{key}({mask} %overflow)").unwrap();
            "%any"
        } else {
            "%overflow"
        };
        writeln!(
            code,
            r#"  %none = insertvalue {out} zeroinitializer, i32 {none}, 0
  %tag = insertvalue {out} zeroinitializer, i32 {tag}, 0
  %some = insertvalue {out} %tag, {repr} %value, {field}, 0
  %result = select i1 {bad}, {out} %none, {out} %some"#
        )
        .unwrap();
        Ok(())
    }
}

impl Backend<'_> {
    /// LLVM targets do not uniformly legalize large integer division and
    /// overflow intrinsics. Keep iN in registers and lend byte-aligned
    /// copies to the allocation-free arithmetic runtime at these sites.
    pub(super) fn wide_arithmetic(
        &mut self,
        int: Integer,
        op: &str,
        mode: Option<Numeric>,
        output: &Ty,
        at: usize,
    ) -> Result<String> {
        let (label, opcode) = match op {
            "*" => ("mul", b'*'),
            "+" => ("add", b'+'),
            "-" => ("sub", b'-'),
            "/" => ("div", b'/'),
            "%" => ("rem", b'/'),
            _ => return Err(unsupported(at, "unknown integer operation")),
        };
        let checked = mode.is_some_and(Numeric::checked);
        let sat = matches!(mode, Some(Numeric::Saturating(_)));
        let variant = if checked {
            "checked"
        } else if sat {
            "sat"
        } else {
            "plain"
        };
        let bits = int.runtime_bits();
        let name = format!("wide.{variant}.{label}.{bits}");
        if !self.symbols.insert(name.clone()) {
            return Ok(name);
        }
        self.format_runtime = true;
        self.intrinsic("eidos_rt_fixed", "i32", "i32, i32, ptr, ptr, ptr, ptr");
        let repr = format!("i{}", int.bits);
        let storage = format!("i{}", int.bits.next_multiple_of(8));
        let out = layout::ty(self.world, output, at)?;
        let mut body = format!("define internal {out} @{name}({repr} %x, {repr} %y) {{\n");
        for arg in ["x", "y"] {
            writeln!(body, "  %{arg}buf = alloca {storage}").unwrap();
            if repr == storage {
                writeln!(body, "  store {repr} %{arg}, ptr %{arg}buf").unwrap();
            } else {
                writeln!(body, "  %{arg}pad = zext {repr} %{arg} to {storage}\n  store {storage} %{arg}pad, ptr %{arg}buf").unwrap();
            }
        }
        let flags = u32::from(opcode) + u32::from(sat) * 256;
        writeln!(body, "  %out = alloca {storage}\n  %rem = alloca {storage}\n  store {storage} 0, ptr %out\n  store {storage} 0, ptr %rem\n  %status = call i32 @eidos_rt_fixed(i32 {bits}, i32 {flags}, ptr %xbuf, ptr %ybuf, ptr %out, ptr %rem)\n  %overflow = icmp ne i32 %status, 0").unwrap();
        if opcode == b'/' {
            self.symbols.insert("host.abort".into());
            body.push_str("  br i1 %overflow, label %error, label %ok\nerror:\n  call void @host.abort()\n  unreachable\nok:\n");
        }
        let src = if op == "%" { "rem" } else { "out" };
        writeln!(body, "  %value = load {repr}, ptr %{src}").unwrap();
        if checked {
            Shape::new(self.world, output.parts().1[0], at)?
                .checked(self, &mut body, output, at)?;
            writeln!(body, "  ret {out} %result\n}}").unwrap();
        } else {
            writeln!(body, "  ret {out} %value\n}}").unwrap();
        }
        self.output.push_str(&body);
        Ok(name)
    }

    pub(super) fn intrinsic(&mut self, name: &str, out: &str, args: &str) {
        if self.symbols.insert(name.into()) {
            writeln!(self.output, "declare {out} @{name}({args})").unwrap();
        }
    }
    pub(super) fn arithmetic(
        &mut self,
        op: Numeric,
        input: &Ty,
        output: &Ty,
        at: usize,
    ) -> Result<String> {
        let shape = Shape::new(self.world, input, at)?;
        let repr = &shape.repr;
        let (kind, saturate) = match op {
            Numeric::Fma if self.freestanding => return self.fused_multiply_add(input, repr, at),
            Numeric::Fma => {
                let key = format!("llvm.fma.{}", shape.suffix(shape.scalar.root()));
                self.intrinsic(&key, repr, &format!("{repr}, {repr}, {repr}"));
                return Ok(key);
            }
            Numeric::Checked(kind) => (kind, false),
            Numeric::Saturating(kind) => (kind, true),
        };
        let int =
            Integer::of(&shape.scalar).ok_or_else(|| unsupported(at, "expected integer type"))?;
        if int.bits > 64 {
            let operator = match kind {
                Arithmetic::Add => "+",
                Arithmetic::Sub => "-",
                Arithmetic::Mul => "*",
            };
            return self.wide_arithmetic(int, operator, Some(op), output, at);
        }
        let sign = if int.signed { "s" } else { "u" };
        let suffix = shape.suffix(&format!("i{}", int.bits));
        let op = format!("{sign}{}", kind.name());
        let args = format!("{repr}, {repr}");
        if saturate && kind != Arithmetic::Mul {
            let key = format!("llvm.{op}.sat.{suffix}");
            self.intrinsic(&key, repr, &args);
            return Ok(key);
        }
        let name = if saturate { "saturating" } else { "checked" };
        let key = format!("{name}.{op}.{suffix}");
        if !self.symbols.insert(key.clone()) {
            return Ok(key);
        }
        let intrinsic = format!("llvm.{op}.with.overflow.{suffix}");
        let pair = format!("{{ {repr}, {} }}", shape.mask());
        self.intrinsic(&intrinsic, &pair, &args);
        let out = layout::ty(self.world, output, at)?;
        let mut code = format!(
            r#"define internal {out} @{key}({repr} %a, {repr} %b) {{
  %pair = call {pair} @{intrinsic}({repr} %a, {repr} %b)
  %value = extractvalue {pair} %pair, 0
  %overflow = extractvalue {pair} %pair, 1
"#
        );
        if saturate {
            shape.saturate_product(&mut code, int);
        } else {
            shape.checked(self, &mut code, output, at)?;
        }
        writeln!(code, "  ret {out} %result\n}}").unwrap();
        self.output.push_str(&code);
        Ok(key)
    }
}
