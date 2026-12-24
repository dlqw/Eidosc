//! Work entries borrow both roots. Push in reverse field order so the
//! first unequal field terminates comparison before its later siblings.
use super::*;

impl Backend<'_> {
    pub(super) fn iterative_equality(&mut self, out: &mut String, t: &Ty, at: usize) -> Result<()> {
        if self.symbols.insert("eq.run".into()) {
            self.ensure_work();
            runtime_ir!(self, "equality/work.ll");
        }
        let step = self.eq_step(t, at)?;
        let repr = layout::ty(self.world, t, at)?;
        writeln!(
            out,
            r#"  %left = alloca {repr}
  %right = alloca {repr}
  store {repr} %a, ptr %left
  store {repr} %b, ptr %right
  %same = call i1 @eq.run(ptr @{step}, ptr %left, ptr %right)
  ret i1 %same"#
        )
        .unwrap();
        Ok(())
    }

    pub(super) fn eq_step(&mut self, t: &Ty, at: usize) -> Result<String> {
        t.check_instantiation("equality", at)?;
        let key = format!("eq.step.{}", self.memory_id(t));
        if !self.symbols.insert(key.clone()) {
            return Ok(key);
        }
        let mut out =
            format!("define internal i1 @{key}(ptr %work, ptr %a, ptr %b, i64 %index) {{\n");
        crate::recurse(|| {
            if t.root() == "Dict.Map" {
                self.container_step(&mut out, &key, t, at)
            } else if t.root() == "Array" {
                self.eq_array_step(&mut out, &key, array::element(t, at)?, at, None)
            } else if t.root() == "Queue.Queue" {
                let root = layout::ty(self.world, t, at)?;
                self.eq_array_step(&mut out, &key, &t.parts().1[0], at, Some(&root))
            } else if let Ty::Tuple(fields) = t {
                let repr = layout::ty(self.world, t, at)?;
                self.eq_queue(&mut out, &repr, None, fields, at)
            } else if self.world.data.contains_key(t.root())
                && layout::record(self.world, t).is_none()
            {
                self.eq_variant_step(&mut out, t, at)
            } else {
                let leaf = self.equality(t, at)?;
                let repr = layout::ty(self.world, t, at)?;
                writeln!(
                    out,
                    r#"  %x = load {repr}, ptr %a, align 1
  %y = load {repr}, ptr %b, align 1
  %same = call i1 @{leaf}({repr} %x, {repr} %y)
  ret i1 %same"#
                )
                .unwrap();
                Ok(())
            }
        })?;
        out.push_str("}\n");
        self.output.push_str(&out);
        Ok(key)
    }

    fn eq_variant_step(&mut self, out: &mut String, t: &Ty, at: usize) -> Result<()> {
        let variants = self.reachable_variants(t, at)?;
        let repr = layout::payload(self.world, t, at)?;
        for s in ["a", "b"] {
            if memory::managed(self.world, t) {
                writeln!(out,"  %{s}.cell = load ptr, ptr %{s}, align 1\n  %{s}.data = getelementptr %header, ptr %{s}.cell, i64 1").unwrap();
            } else {
                writeln!(out, "  %{s}.data = getelementptr i8, ptr %{s}, i64 0").unwrap();
            }
            writeln!(out, "  %{s}.tag = load i32, ptr %{s}.data, align 1").unwrap();
        }
        out.push_str("  %same = icmp eq i32 %a.tag, %b.tag\n  br i1 %same, label %match, label %different\nmatch:\n  switch i32 %a.tag, label %different [\n");
        for (id, _) in &variants {
            writeln!(out, "    i32 {id}, label %case{id}").unwrap();
        }
        out.push_str("  ]\ndifferent:\n  ret i1 false\n");
        for (id, (_, fields)) in &variants {
            writeln!(out, "case{id}:").unwrap();
            self.eq_queue(out, &repr, Some(id + 1), fields, at)?;
        }
        Ok(())
    }

    fn eq_queue(
        &mut self,
        out: &mut String,
        repr: &str,
        variant: Option<usize>,
        fields: &[Ty],
        at: usize,
    ) -> Result<()> {
        let base = variant.map_or_else(|| ", i32 0".into(), |n| format!(".data, i32 0, i32 {n}"));
        for (i, field) in fields.iter().enumerate().rev() {
            let step = self.eq_step(field, at)?;
            let id = format!("f{}.{i}", variant.unwrap_or_default());
            for s in ["a", "b"] {
                writeln!(
                    out,
                    "  %{s}.{id} = getelementptr {repr}, ptr %{s}{base}, i32 {i}"
                )
                .unwrap();
            }
            writeln!(
                out,
                "  call void @work.push(ptr %work, ptr @{step}, ptr %a.{id}, ptr %b.{id}, i64 0)"
            )
            .unwrap();
        }
        out.push_str("  ret i1 true\n");
        Ok(())
    }

    fn eq_array_step(
        &mut self,
        out: &mut String,
        key: &str,
        item: &Ty,
        at: usize,
        queue: Option<&str>,
    ) -> Result<()> {
        let step = self.eq_step(item, at)?;
        let repr = layout::ty(self.world, item, at)?;
        if let Some(root) = queue {
            writeln!(
                out,
                r#"  %qx = load {root}, ptr %a, align 1
  %qy = load {root}, ptr %b, align 1
  %x = extractvalue {root} %qx, 1, 0
  %y = extractvalue {root} %qy, 1, 0
  %hx = extractvalue {root} %qx, 1, 1
  %hy = extractvalue {root} %qy, 1, 1
  %n = extractvalue {root} %qx, 1, 2
  %m = extractvalue {root} %qy, 1, 2
  %left = getelementptr %header, ptr %x, i64 1
  %right = getelementptr %header, ptr %y, i64 1
  %ix = add i64 %index, %hx
  %iy = add i64 %index, %hy"#
            )
            .unwrap();
        } else {
            out.push_str(
                r#"  %x = load ptr, ptr %a, align 1
  %y = load ptr, ptr %b, align 1
  %left = getelementptr %header, ptr %x, i64 1
  %right = getelementptr %header, ptr %y, i64 1
  %n = load i64, ptr %left, align 1
  %m = load i64, ptr %right, align 1
  %ix = add i64 %index, 0
  %iy = add i64 %index, 0
"#,
            );
        }
        writeln!(
            out,
            r#"  %same = icmp eq i64 %n, %m
  br i1 %same, label %test, label %different
different:
  ret i1 false
test:
  %end = icmp eq i64 %index, %n
  br i1 %end, label %done, label %advance
advance:
  %next = add i64 %index, 1
  %last = icmp eq i64 %next, %n
  br i1 %last, label %item, label %more
more:
  call void @work.push(ptr %work, ptr @{key}, ptr %a, ptr %b, i64 %next)
  br label %item
item:
  %xs = getelementptr i64, ptr %left, i64 1
  %ys = getelementptr i64, ptr %right, i64 1
  %px = getelementptr {repr}, ptr %xs, i64 %ix
  %py = getelementptr {repr}, ptr %ys, i64 %iy
  call void @work.push(ptr %work, ptr @{step}, ptr %px, ptr %py, i64 0)
  br label %done
done:
  ret i1 true"#
        )
        .unwrap();
        Ok(())
    }
}
