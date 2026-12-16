use super::*;
mod walk;

fn text(out: &mut String, s: &str) {
    for byte in s.bytes() {
        writeln!(out, "  call void @write.byte(ptr %sink, i32 {byte})").unwrap()
    }
}
impl Backend<'_> {
    pub(super) fn display_adapters(&mut self) {
        if self.symbols.insert("display.adapters".into()) {
            self.output
                .push_str("define internal void @display.adapters(ptr %sink) {\n");
            text(&mut self.output, "<function>");
            self.output.push_str("  ret void\n}\n");
        }
    }
    pub(super) fn display(&mut self, t: &Ty, at: usize) -> Result<String> {
        if let Some(key) = self.displays.get(t) {
            return Ok(key.clone());
        }
        t.check_instantiation("display", at)?;
        crate::recurse(|| self.emit_display(t, at))
    }
    fn emit_display(&mut self, t: &Ty, at: usize) -> Result<String> {
        let key = format!("display.{}", self.displays.len());
        self.displays.insert(t.clone(), key.clone());
        if t.root() == "Text" {
            self.print_text(&key);
            return Ok(key);
        }
        if t.root() == "Array" {
            self.print_array(&key, t, at)?;
            return Ok(key);
        }
        let repr = layout::ty(self.world, t, at)?;
        if self.world.data.get(t.root()).is_some_and(|d| d.opaque) {
            writeln!(
                self.output,
                "define internal void @{key}(ptr %sink, {repr} %x) {{"
            )
            .unwrap();
            text(&mut self.output, "<opaque>");
            self.output.push_str("  ret void\n}\n");
            return Ok(key);
        }
        if t.root() == "dyn" || memory::managed(self.world, t) {
            self.iterative_display(&key, t, at)?;
            return Ok(key);
        }
        let mut out = format!("define internal void @{key}(ptr %sink, {repr} %x) {{\n");
        if t.root() == "#empty" {
            out.push_str("  unreachable\n}\n");
            self.output.push_str(&out);
            return Ok(key);
        } else if let Some(first) = t.adapter_fields().and_then(|fields| fields.first())
            && !matches!(first, Ty::Fn(..))
        {
            // Every specialization denotes the same source value.
            let child = self.display(first, at)?;
            let ty = layout::ty(self.world, first, at)?;
            writeln!(
                out,
                "  %value = extractvalue {repr} %x, 0\n  call void @{child}(ptr %sink, {ty} %value)"
            )
            .unwrap();
        } else if matches!(t, Ty::Fn(..)) || t.adapter_fields().is_some() {
            text(&mut out, "<function>");
        } else if t.root() == "Callback" {
            text(&mut out, "<callback>");
        } else if t.root() == "Graph" {
            text(&mut out, "<graph>");
        } else if t.root() == "NodeId" {
            text(&mut out, "NodeId { slot: ");
            out.push_str("  %slot = extractvalue {i64,i64} %x, 0\n  call void @write.digits(ptr %sink, i64 %slot)\n");
            text(&mut out, ", generation: ");
            out.push_str("  %generation = extractvalue {i64,i64} %x, 1\n  call void @write.digits(ptr %sink, i64 %generation)\n");
            text(&mut out, " }");
        } else if let Some(fields) = layout::record(self.world, t) {
            text(&mut out, &self.world.data[t.root()].variants[0].0);
            self.print_fields(&mut out, &repr, None, fields, at)?;
        } else if let Ty::Tuple(fields) = t {
            self.print_fields(&mut out, &repr, None, fields, at)?;
        } else if t.root() == "bool" {
            out.push_str("  br i1 %x, label %yes, label %no\nyes:\n");
            text(&mut out, "true");
            out.push_str("  ret void\nno:\n");
            text(&mut out, "false");
        } else if matches!(t.root(), "f32" | "f64") {
            self.format_runtime = true;
            let runtime = format!("eidos_rt_{}", t.root());
            writeln!(self.output, "declare void @{runtime}(ptr, ptr, {repr})").unwrap();
            writeln!(
                out,
                "  call void @{runtime}(ptr %sink, ptr @write.byte, {repr} %x)"
            )
            .unwrap();
        } else if matches!(t.root(), "Simd" | "Mask") {
            let parts = t.parts().1;
            let item = if t.root() == "Mask" {
                Ty::name("bool")
            } else {
                parts[0].clone()
            };
            let item_repr = layout::ty(self.world, &item, at)?;
            let print = self.display(&item, at)?;
            let n = parts
                .last()
                .unwrap()
                .root()
                .parse::<usize>()
                .map_err(|_| unsupported(at, "invalid vector width"))?;
            text(&mut out, "Simd([");
            for k in 0..n {
                if k != 0 {
                    text(&mut out, ", ")
                }
                writeln!(out,"  %lane{k} = extractelement {repr} %x, i32 {k}\n  call void @{print}(ptr %sink, {item_repr} %lane{k})").unwrap()
            }
            text(&mut out, "])");
        } else if let Some(int) = crate::numeric::Integer::of(t)
            && int.bits > 64
        {
            self.format_runtime = true;
            self.intrinsic("eidos_rt_wide", "void", "ptr, ptr, ptr, i32");
            let bits = int.runtime_bits();
            let storage = int.bits.next_multiple_of(8);
            writeln!(out, "  %buf = alloca i{storage}").unwrap();
            if storage != int.bits {
                writeln!(
                    out,
                    "  %pad = zext {repr} %x to i{storage}\n  store i{storage} %pad, ptr %buf"
                )
                .unwrap();
            } else {
                writeln!(out, "  store {repr} %x, ptr %buf").unwrap();
            }
            writeln!(
                out,
                "  call void @eidos_rt_wide(ptr %sink, ptr @write.byte, ptr %buf, i32 {bits})"
            )
            .unwrap();
        } else if repr.starts_with('i') {
            let signed = t.root().starts_with('i');
            let func = if signed { "signed" } else { "digits" };
            let n = if repr == "i64" {
                "%x"
            } else {
                let op = if signed { "sext" } else { "zext" };
                writeln!(out, "  %wide = {op} {repr} %x to i64").unwrap();
                "%wide"
            };
            writeln!(out, "  call void @write.{func}(ptr %sink, i64 {n})").unwrap();
        } else if self.world.data.contains_key(t.root()) {
            let variants = layout::variants(self.world, t, at)?;
            writeln!(
                out,
                "  %tag = extractvalue {repr} %x, 0\n  switch i32 %tag, label %bad ["
            )
            .unwrap();
            for i in 0..variants.len() {
                writeln!(out, "    i32 {i}, label %case{i}").unwrap()
            }
            out.push_str("  ]\nbad:\n  unreachable\n");
            for (i, (tag, fields)) in variants.iter().enumerate() {
                writeln!(out, "case{i}:").unwrap();
                text(&mut out, tag.rsplit('.').next().unwrap());
                if !fields.is_empty() {
                    self.print_fields(&mut out, &repr, Some(i + 1), fields, at)?
                }
                out.push_str("  ret void\n");
            }
            out.push_str("}\n");
            self.output.push_str(&out);
            return Ok(key);
        } else {
            return Err(unsupported(at, format!("printing {t}")));
        }
        out.push_str("  ret void\n}\n");
        self.output.push_str(&out);
        Ok(key)
    }
    fn print_fields(
        &mut self,
        out: &mut String,
        repr: &str,
        variant: Option<usize>,
        fields: &[Ty],
        at: usize,
    ) -> Result<()> {
        text(out, "(");
        let path = variant.map(|i| format!("{i}, ")).unwrap_or_default();
        for (i, t) in fields.iter().enumerate() {
            if i > 0 {
                text(out, ", ")
            }
            let print = self.display(t, at)?;
            let field = layout::ty(self.world, t, at)?;
            let name = format!("%v{}.f{i}", variant.unwrap_or_default());
            writeln!(
                out,
                "  {name} = extractvalue {repr} %x, {path}{i}\n  call void @{print}(ptr %sink, {field} {name})"
            )
            .unwrap();
        }
        text(out, ")");
        Ok(())
    }
}
