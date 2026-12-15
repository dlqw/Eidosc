//! Structural equality borrows operands and compares only active fields.
//! Never use address equality: even a shared object can contain a NaN.
use super::*;
mod containers;
mod walk;

impl Backend<'_> {
    pub(super) fn equality(&mut self, t: &Ty, at: usize) -> Result<String> {
        t.check_instantiation("equality", at)?;
        if t.root() == "NodeId" {
            return self.equality(&layout::storage(self.world, t, at)?, at);
        }
        let name = format!("eq.{}", self.memory_id(t));
        if self.symbols.insert(name.clone()) {
            self.pending_equality.push((t.clone(), at));
        }
        Ok(name)
    }

    pub(super) fn emit_comparisons(&mut self) -> Result<()> {
        while let Some((t, at)) = self.pending_equality.pop() {
            self.emit_equality(&t, at)?;
        }
        Ok(())
    }

    fn emit_equality(&mut self, t: &Ty, at: usize) -> Result<()> {
        let repr = layout::ty(self.world, t, at)?;
        let name = format!("eq.{}", self.memory_id(t));
        let mut code = format!("define internal i1 @{name}({repr} %a, {repr} %b) {{\nentry:\n");
        match t.root() {
            "Text" => {
                self.compare_text();
                code.push_str("  %cmp = call i32 @text.compare(ptr %a, ptr %b)\n  %same = icmp eq i32 %cmp, 0\n  ret i1 %same\n");
            }
            "Array" => self.eq_array(&mut code, array::element(t, at)?, at)?,
            "Simd" | "Mask" => {
                let args = t.parts().1;
                let width = args.last().unwrap().root();
                let cmp = if matches!(args[0].root(), "f32" | "f64") {
                    "fcmp oeq"
                } else {
                    "icmp eq"
                };
                writeln!(code,"  %lanes = {cmp} {repr} %a, %b\n  %bits = bitcast <{width} x i1> %lanes to i{width}\n  %all = icmp eq i{width} %bits, -1\n  ret i1 %all").unwrap();
            }
            _ if let Some(fields) = layout::record(self.world, t) => {
                self.eq_fields(&mut code, &repr, None, fields, at)?
            }
            "Queue.Queue" => self.iterative_equality(&mut code, t, at)?,
            _ if memory::managed(self.world, t)
                && self
                    .world
                    .comparison_storage(t, at, |ty, i| self.has_payload(ty, i))? =>
            {
                self.iterative_equality(&mut code, t, at)?
            }
            _ if self.world.data.contains_key(t.root()) => self.eq_variants(&mut code, t, at)?,
            _ if matches!(t, Ty::Tuple(_)) => {
                let Ty::Tuple(fields) = t else { unreachable!() };
                self.eq_fields(&mut code, &repr, None, fields, at)?;
            }
            _ if repr.starts_with('i') || matches!(repr.as_str(), "float" | "double") => {
                let op = if repr.starts_with('i') {
                    "icmp eq"
                } else {
                    "fcmp oeq"
                };
                writeln!(code, "  %same = {op} {repr} %a, %b\n  ret i1 %same").unwrap();
            }
            _ => return Err(unsupported(at, format!("equality on {t}"))),
        }
        code.push_str("different:\n  ret i1 false\n}\n");
        self.output.push_str(&code);
        Ok(())
    }
    fn eq_variants(&mut self, code: &mut String, t: &Ty, at: usize) -> Result<()> {
        let repr = layout::ty(self.world, &memory::payload(self.world, t, at)?, at)?;
        for side in ["a", "b"] {
            if memory::managed(self.world, t) {
                writeln!(code,"  %{side}.addr = getelementptr %header, ptr %{side}, i64 1\n  %{side}.data = load {repr}, ptr %{side}.addr, align 1").unwrap()
            } else {
                writeln!(code, "  %{side}.data = freeze {repr} %{side}").unwrap()
            }
            writeln!(code, "  %{side}.tag = extractvalue {repr} %{side}.data, 0").unwrap()
        }
        let variants = self.reachable_variants(t, at)?;
        code.push_str("  %same = icmp eq i32 %a.tag, %b.tag\n  br i1 %same, label %match, label %different\nmatch:\n  switch i32 %a.tag, label %different [\n");
        for (id, _) in &variants {
            writeln!(code, "    i32 {id}, label %case{id}").unwrap()
        }
        code.push_str("  ]\n");
        for (id, (_, fields)) in &variants {
            writeln!(code, "case{id}:").unwrap();
            self.eq_fields(code, &repr, Some((*id, t)), fields, at)?;
        }
        Ok(())
    }
    fn eq_fields(
        &mut self,
        code: &mut String,
        repr: &str,
        variant: Option<(usize, &Ty)>,
        fields: &[Ty],
        at: usize,
    ) -> Result<()> {
        let (suffix, path, prefix) = match variant {
            Some((v, _)) => (".data", format!("{}, ", v + 1), format!("v{v}")),
            None => ("", String::new(), String::new()),
        };
        for (k, field) in fields.iter().enumerate() {
            let id = format!("{prefix}.f{k}");
            let ty = layout::ty(self.world, field, at)?;
            let key = self.equality(field, at)?;
            for side in ["a", "b"] {
                writeln!(
                    code,
                    "  %{side}{id} = extractvalue {repr} %{side}{suffix}, {path}{k}"
                )
                .unwrap();
            }
            let last = k + 1 == fields.len();
            let tail = if last
                && variant.is_some_and(|(_, parent)| {
                    crate::world::comparison::tail_field(self.world, parent, field)
                }) {
                "musttail "
            } else {
                ""
            };
            writeln!(
                code,
                "  %same{id} = {tail}call i1 @{key}({ty} %a{id}, {ty} %b{id})"
            )
            .unwrap();
            if last {
                writeln!(code, "  ret i1 %same{id}").unwrap();
                return Ok(());
            }
            writeln!(
                code,
                "  br i1 %same{id}, label %next{id}, label %different\nnext{id}:"
            )
            .unwrap()
        }
        code.push_str("  ret i1 true\n");
        Ok(())
    }
    fn eq_array(&mut self, code: &mut String, item: &Ty, at: usize) -> Result<()> {
        let key = self.equality(item, at)?;
        let ty = layout::ty(self.world, item, at)?;
        writeln!(
            code,
            r#"  %left = getelementptr %header, ptr %a, i64 1
  %right = getelementptr %header, ptr %b, i64 1
  %n = load i64, ptr %left, align 1
  %m = load i64, ptr %right, align 1
  %xs = getelementptr i64, ptr %left, i64 1
  %ys = getelementptr i64, ptr %right, i64 1
  %size = icmp eq i64 %n, %m
  br i1 %size, label %test, label %different
test:
  %index = phi i64 [ 0, %entry ], [ %next, %compare ]
  %end = icmp eq i64 %index, %n
  br i1 %end, label %done, label %compare
compare:
  %px = getelementptr {ty}, ptr %xs, i64 %index
  %py = getelementptr {ty}, ptr %ys, i64 %index
  %x = load {ty}, ptr %px, align 1
  %y = load {ty}, ptr %py, align 1
  %same = call i1 @{key}({ty} %x, {ty} %y)
  %next = add i64 %index, 1
  br i1 %same, label %test, label %different
done:
  ret i1 true"#
        )
        .unwrap();
        Ok(())
    }
}
