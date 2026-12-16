//! Byte arrays and Text have the same layout and destructor. Conversion
//! transfers one reference. Only the conversion to Text needs validation.
use super::*;
use layout::OptionLayout;

impl Backend<'_> {
    pub(in crate::llvm) fn validate_utf8(&mut self) {
        self.format_runtime = true;
        self.intrinsic("eidos_rt_utf8", "i32", "ptr, i64");
    }

    pub(in crate::llvm) fn text_operation(
        &mut self,
        name: &str,
        result: &Ty,
        at: usize,
    ) -> Result<String> {
        if !self.symbols.insert(name.into()) {
            return Ok(name.into());
        }
        self.ensure_rc();
        self.text_view();
        match name {
            "Text.fromBytes" => self.decode_text(&OptionLayout::new(self.world, result, at)?),
            "Text.slice" => {
                self.text_storage(at)?;
                self.slice_text(&OptionLayout::new(self.world, result, at)?);
            }
            "Text.join" => {
                self.text_storage(at)?;
                runtime_ir!(self, "text/join.ll");
            }
            "Text.replace" => {
                self.text_storage(at)?;
                self.format_runtime = true;
                runtime_ir!(self, "text/replace.ll");
            }
            "Text.trim" => {
                self.text_storage(at)?;
                self.format_runtime = true;
                runtime_ir!(self, "text/trim.ll");
            }
            "Locale.resolve" => {
                self.format_runtime = true;
                self.output.push_str(
                    r#"declare i64 @eidos_rt_locale(ptr, i64)
define internal i64 @Locale.resolve(ptr %s) {
  %data = call ptr @text.data(ptr %s)
  %size = call i64 @text.length(ptr %s)
  %id = call i64 @eidos_rt_locale(ptr %data, i64 %size)
  ret i64 %id
}
"#,
                );
            }
            "Locale.category" => {
                self.format_runtime = true;
                self.output.push_str(
                    r#"declare i32 @eidos_rt_category(i32, i64, ptr, i64)
define internal i32 @Locale.category(i32 %kind, i64 %id, ptr %s) {
  %data = call ptr @text.data(ptr %s)
  %size = call i64 @text.length(ptr %s)
  %category = call i32 @eidos_rt_category(i32 %kind, i64 %id, ptr %data, i64 %size)
  ret i32 %category
}
"#,
                );
            }
            "Locale.render" => {
                self.text_storage(at)?;
                self.format_runtime = true;
                self.output.push_str(
                    r#"declare i64 @eidos_rt_render(i32, i64, ptr, i64, ptr)
define internal ptr @Locale.render(i32 %kind, i64 %id, ptr %s) {
  %data = call ptr @text.data(ptr %s)
  %size = call i64 @text.length(ptr %s)
  %n = call i64 @eidos_rt_render(i32 %kind, i64 %id, ptr %data, i64 %size, ptr null)
  %result = call ptr @text.allocate(i64 %n)
  %target = call ptr @text.data(ptr %result)
  call i64 @eidos_rt_render(i32 %kind, i64 %id, ptr %data, i64 %size, ptr %target)
  ret ptr %result
}
"#,
                );
            }
            "Net.request" => {
                self.text_storage(at)?;
                self.format_runtime = true;
                runtime_ir!(self, "text/net.ll");
            }
            "Compression.run" => {
                self.text_storage(at)?;
                self.format_runtime = true;
                runtime_ir!(self, "text/compression.ll");
            }
            "Unicode.transform" => {
                self.text_storage(at)?;
                self.format_runtime = true;
                let alloc = self.array_allocator(&Ty::name("Array").app(Ty::name("u32")), at)?;
                writeln!(
                    self.output,
                    r#"declare i64 @eidos_rt_unicode_size(i32, ptr, i64)
declare ptr @eidos_rt_unicode(i32, ptr, i64, ptr, i64, ptr)
define internal ptr @Unicode.transform(i32 %mode, ptr %s) {{
  %size = alloca i64
  %p = call ptr @text.data(ptr %s)
  %len = call i64 @text.length(ptr %s)
  %n = call i64 @eidos_rt_unicode_size(i32 %mode, ptr %p, i64 %len)
  %work = call ptr @{alloc}(i64 %n)
  %buffer = call ptr @text.data(ptr %work)
  %data = call ptr @eidos_rt_unicode(i32 %mode, ptr %p, i64 %len, ptr %buffer, i64 %n, ptr %size)
  %bytes = load i64, ptr %size
  %result = call ptr @text.copy(ptr %data, i64 %bytes)
  %released = call ptr @rc.release(ptr %work, ptr null)
  call void @rc.drain(ptr %released)
  ret ptr %result
}}"#
                )
                .unwrap();
            }
            "Unicode.graphemes" | "Text.split" | "Text.lines" => {
                self.split_text(name, result, at)?
            }
            "Text.scalarCount" => {
                self.format_runtime = true;
                self.output.push_str(
                    r#"declare i64 @eidos_rt_scalars(ptr, i64)
define internal i64 @Text.scalarCount(ptr %s) {
  %data = call ptr @text.data(ptr %s)
  %n = call i64 @text.length(ptr %s)
  %count = call i64 @eidos_rt_scalars(ptr %data, i64 %n)
  ret i64 %count
}
"#,
                );
            }
            "Text.startsWith" => self.text_predicate(name, 0),
            "Text.endsWith" => self.text_predicate(name, 1),
            "Text.contains" => self.text_predicate(name, 2),
            _ => return Err(unsupported(at, name)),
        }
        Ok(name.into())
    }

    fn text_predicate(&mut self, name: &str, op: u32) {
        self.format_runtime = true;
        self.intrinsic("eidos_rt_matches", "i32", "ptr, i64, ptr, i64, i32");
        writeln!(
            self.output,
            r#"define internal i1 @{name}(ptr %pattern, ptr %s) {{
  %p = call ptr @text.data(ptr %pattern)
  %size = call i64 @text.length(ptr %pattern)
  %data = call ptr @text.data(ptr %s)
  %n = call i64 @text.length(ptr %s)
  %r = call i32 @eidos_rt_matches(ptr %p, i64 %size, ptr %data, i64 %n, i32 {op})
  %yes = icmp ne i32 %r, 0
  ret i1 %yes
}}"#
        )
        .unwrap();
    }

    pub(in crate::llvm) fn text_view(&mut self) {
        if self.symbols.insert("text.data".into()) {
            runtime_ir!(self, "text/view.ll");
        }
    }

    pub(in crate::llvm) fn text_storage(&mut self, at: usize) -> Result<()> {
        self.text_view();
        if self.symbols.insert("text.allocate".into()) {
            let alloc = self.array_allocator(&Ty::name("Array").app(Ty::name("u8")), at)?;
            self.intrinsic("llvm.memcpy.p0.p0.i64", "void", "ptr, ptr, i64, i1 immarg");
            writeln!(
                self.output,
                r#"define internal ptr @text.allocate(i64 %len) alwaysinline {{
  %s = call ptr @{alloc}(i64 %len)
  ret ptr %s
}}
define internal ptr @text.copy(ptr %src, i64 %len) {{
  %s = call ptr @text.allocate(i64 %len)
  %dest = call ptr @text.data(ptr %s)
  call void @llvm.memcpy.p0.p0.i64(ptr %dest, ptr %src, i64 %len, i1 false)
  ret ptr %s
}}"#
            )
            .unwrap();
        }
        Ok(())
    }

    fn decode_text(&mut self, out: &OptionLayout) {
        self.validate_utf8();
        writeln!(
            self.output,
            r#"define internal {} @Text.fromBytes(ptr %value) {{
  %data = call ptr @text.data(ptr %value)
  %n = call i64 @text.length(ptr %value)
  %status = call i32 @eidos_rt_utf8(ptr %data, i64 %n)
  %ok = icmp ne i32 %status, 0
  br i1 %ok, label %success, label %failure
success:
{}
failure:
  %work = call ptr @rc.release(ptr %value, ptr null)
  call void @rc.drain(ptr %work)
{}
}}"#,
            out.repr,
            out.success(),
            out.failure()
        )
        .unwrap();
    }

    fn slice_text(&mut self, out: &OptionLayout) {
        runtime_ir!(self, "text/slice.ll");
        writeln!(
            self.output,
            r#"define internal {} @Text.slice(ptr %s, i64 %start, i64 %end) {{
  %data = call ptr @text.data(ptr %s)
  %n = call i64 @text.length(ptr %s)
  %ordered = icmp ule i64 %start, %end
  %fits = icmp ule i64 %end, %n
  %range = and i1 %ordered, %fits
  br i1 %range, label %check, label %failure
check:
  %left = call i1 @text.boundary(ptr %data, i64 %n, i64 %start)
  %right = call i1 @text.boundary(ptr %data, i64 %n, i64 %end)
  %valid = and i1 %left, %right
  br i1 %valid, label %slice, label %failure
slice:
  %len = sub i64 %end, %start
  %all = icmp eq i64 %n, %len
  br i1 %all, label %keep, label %copy
keep:
  call void @rc.dup(ptr %s)
  br label %success
copy:
  %src = getelementptr i8, ptr %data, i64 %start
  %part = call ptr @text.copy(ptr %src, i64 %len)
  br label %success
success:
  %value = phi ptr [ %s, %keep ], [ %part, %copy ]
{}
failure:
{}
}}"#,
            out.repr,
            out.success(),
            out.failure()
        )
        .unwrap();
    }

    fn split_text(&mut self, name: &str, result: &Ty, at: usize) -> Result<()> {
        self.text_storage(at)?;
        self.format_runtime = true;
        let (alloc, push) = self.builder(result, at)?;
        if self.symbols.insert("text.part".into()) {
            writeln!(
                self.output,
                r#"declare void @eidos_rt_split(ptr, i64, ptr, i64, ptr, ptr)
define internal void @text.part(ptr %sink, ptr %src, i64 %n) {{
  %part = call ptr @text.copy(ptr %src, i64 %n)
  call {{}} @{push}(ptr %sink, ptr %part)
  ret void
}}"#
            )
            .unwrap();
        }
        let (param, setup, pattern) = if name == "Unicode.graphemes" {
            ("", "", "ptr null, i64 1")
        } else if name == "Text.lines" {
            ("", "", "ptr null, i64 0")
        } else {
            (
                "ptr %pattern, ",
                "  %p = call ptr @text.data(ptr %pattern)\n  %size = call i64 @text.length(ptr %pattern)\n",
                "ptr %p, i64 %size",
            )
        };
        writeln!(
            self.output,
            r#"define internal ptr @{name}({param}ptr %s) {{
{setup}  %data = call ptr @text.data(ptr %s)
  %n = call i64 @text.length(ptr %s)
  %sink = alloca %builder
  %initial = call ptr @{alloc}(i64 0)
  store %builder zeroinitializer, ptr %sink
  store ptr %initial, ptr %sink
  call void @eidos_rt_split({pattern}, ptr %data, i64 %n, ptr %sink, ptr @text.part)
  %result = load ptr, ptr %sink
  ret ptr %result
}}"#
        )
        .unwrap();
        Ok(())
    }
}
