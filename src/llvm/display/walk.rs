//! A step may enqueue borrowed field addresses, never pointers into its
//! own stack frame. Inline products point into their parent. Managed nodes
//! and dynamic receivers keep their backing storage through the root.
use super::*;

impl Backend<'_> {
    pub(super) fn iterative_display(&mut self, key: &str, t: &Ty, at: usize) -> Result<()> {
        if self.symbols.insert("display.run".into()) {
            self.ensure_work();
            runtime_ir!(self, "display/work.ll");
        }
        let repr = layout::ty(self.world, t, at)?;
        let step = self.display_step(t, at)?;
        writeln!(
            self.output,
            r#"define internal void @{key}(ptr %sink, {repr} %value) {{
  %root = alloca {repr}
  store {repr} %value, ptr %root
  call void @display.run(ptr %sink, ptr @{step}, ptr %root)
  ret void
}}"#
        )
        .unwrap();
        Ok(())
    }

    pub(in crate::llvm) fn display_step(&mut self, t: &Ty, at: usize) -> Result<String> {
        if let Some(key) = self.display_steps.get(t) {
            return Ok(key.clone());
        }
        t.check_instantiation("display", at)?;
        let key = format!("display.step.{}", self.display_steps.len());
        self.display_steps.insert(t.clone(), key.clone());
        self.pending_display.push((t.clone(), at));
        Ok(key)
    }

    /// Generate steps only after all allocation and conversion sites are
    /// known. A non-regular edge can change the element type indefinitely,
    /// but a compiled module constructs a finite set of node layouts.
    pub(in crate::llvm) fn emit_display_steps(&mut self) -> Result<()> {
        while let Some((t, at)) = self.pending_display.pop() {
            let key = self.display_steps[&t].clone();
            let mut code = format!(
                "define internal void @{key}(ptr %sink, ptr %work, ptr %addr, i64 %index) {{\n"
            );
            self.step_body(&mut code, &key, &t, at)?;
            code.push_str("  ret void\n}\n");
            self.output.push_str(&code);
        }
        Ok(())
    }

    fn step_body(&mut self, out: &mut String, key: &str, t: &Ty, at: usize) -> Result<()> {
        let repr = layout::ty(self.world, t, at)?;
        if t.root() == "Array" {
            return self.array_step(out, key, t, at);
        }
        if self.world.data.get(t.root()).is_some_and(|d| d.opaque) {
            text(out, "<opaque>");
        } else if t.root() == "dyn" {
            let index = self.world.dynamic(t.parts().1[0].root(), at)?.methods.len();
            writeln!(
                out,
                r#"  %x = load {repr}, ptr %addr, align 1
  %table = extractvalue {repr} %x, 0
  %env = extractvalue {repr} %x, 1
  %slot = getelementptr ptr, ptr %table, i64 {index}
  %print = load ptr, ptr %slot
  call void %print(ptr %work, ptr %env)"#
            )
            .unwrap();
        } else if let Ty::Tuple(fields) = t {
            self.queue_fields(out, &repr, None, fields, at)?;
        } else if self.world.data.contains_key(t.root()) && layout::record(self.world, t).is_none()
        {
            self.variant_step(out, t, at)?;
        } else {
            let print = self.display(t, at)?;
            writeln!(out,"  %value = load {repr}, ptr %addr, align 1\n  call void @{print}(ptr %sink, {repr} %value)").unwrap();
        }
        Ok(())
    }

    fn array_step(&mut self, out: &mut String, key: &str, t: &Ty, at: usize) -> Result<()> {
        let item = array::element(t, at)?;
        let repr = layout::ty(self.world, item, at)?;
        let step = self.display_step(item, at)?;
        writeln!(
            out,
            r#"  %cell = load ptr, ptr %addr, align 1
  %length = getelementptr %header, ptr %cell, i64 1
  %n = load i64, ptr %length, align 1
  %first = icmp eq i64 %index, 0
  br i1 %first, label %open, label %test
open:
  call void @write.byte(ptr %sink, i32 91)
  br label %test
test:
  %end = icmp eq i64 %index, %n
  br i1 %end, label %close, label %separator
separator:
  br i1 %first, label %item, label %comma
comma:
  call void @display.comma(ptr %sink, ptr %work, ptr null, i64 0)
  br label %item
item:
  %next = add i64 %index, 1
  %data = getelementptr i64, ptr %length, i64 1
  %element = getelementptr {repr}, ptr %data, i64 %index
  call void @display.push(ptr %work, ptr @{key}, ptr %addr, i64 %next)
  call void @display.push(ptr %work, ptr @{step}, ptr %element, i64 0)
  ret void
close:
  call void @write.byte(ptr %sink, i32 93)"#
        )
        .unwrap();
        Ok(())
    }

    fn variant_step(&mut self, out: &mut String, t: &Ty, at: usize) -> Result<()> {
        let managed = memory::managed(self.world, t);
        let variants = self.reachable_variants(t, at)?;
        if variants.is_empty() {
            out.push_str("  unreachable\nexit:\n");
            return Ok(());
        }
        let repr = layout::ty(self.world, &memory::payload(self.world, t, at)?, at)?;
        if managed {
            out.push_str("  %cell = load ptr, ptr %addr, align 1\n  %data = getelementptr %header, ptr %cell, i64 1\n");
        } else {
            out.push_str("  %data = getelementptr i8, ptr %addr, i64 0\n");
        }
        out.push_str("  %tag = load i32, ptr %data, align 1\n  switch i32 %tag, label %bad [\n");
        for (i, _) in &variants {
            writeln!(out, "    i32 {i}, label %case{i}").unwrap();
        }
        out.push_str("  ]\nbad:\n  unreachable\n");
        for (index, (i, (tag, fields))) in variants.iter().enumerate() {
            writeln!(out, "case{i}:").unwrap();
            text(out, tag.rsplit('.').next().unwrap());
            if !fields.is_empty() {
                self.queue_fields(out, &repr, Some(i + 1), fields, at)?;
            }
            if index + 1 != variants.len() {
                out.push_str("  ret void\n");
            }
        }
        Ok(())
    }

    fn queue_fields(
        &mut self,
        out: &mut String,
        repr: &str,
        variant: Option<usize>,
        fields: &[Ty],
        at: usize,
    ) -> Result<()> {
        text(out, "(");
        out.push_str("  call void @display.push(ptr %work, ptr null, ptr null, i64 1)\n");
        let base = variant.map_or_else(
            || "ptr %addr, i32 0".into(),
            |i| format!("ptr %data, i32 0, i32 {i}"),
        );
        for (i, t) in fields.iter().enumerate().rev() {
            let step = self.display_step(t, at)?;
            let name = format!("%field{}.{}", variant.unwrap_or_default(), i);
            writeln!(out,"  {name} = getelementptr {repr}, {base}, i32 {i}\n  call void @display.push(ptr %work, ptr @{step}, ptr {name}, i64 0)").unwrap();
            if i != 0 {
                out.push_str(
                    "  call void @display.push(ptr %work, ptr @display.comma, ptr null, i64 0)\n",
                );
            }
        }
        Ok(())
    }
}
