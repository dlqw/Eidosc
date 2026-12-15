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
    fn constant(&self, int: Integer, value: i128) -> String {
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
