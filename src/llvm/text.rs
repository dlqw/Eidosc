//! Text is an immutable length-delimited UTF-8 buffer. Literal storage uses
//! an immortal header, so the same ownership operations work on both forms.
use super::*;
mod operations;

impl Backend<'_> {
    pub(super) fn text_constant(&mut self, s: &str) -> String {
        if let Some(name) = self.strings.get(s) {
            return name.clone();
        }
        let name = format!("@text.{}", self.strings.len());
        let n = s.len();
        let mut bytes = String::with_capacity(n * 3);
        for x in s.as_bytes() {
            write!(bytes, "\\{x:02X}").unwrap()
        }
        writeln!(self.output,r#"{name} = private unnamed_addr constant {{%header, i64, [{n} x i8]}} {{%header {{i64 -1, ptr null, ptr null}}, i64 {n}, [{n} x i8] c"{bytes}"}}, align 8"#).unwrap();
        self.strings.insert(s.into(), name.clone());
        name
    }
    pub(super) fn compare_text(&mut self) {
        if self.symbols.insert("text.compare".into()) {
            runtime_ir!(self, "text_compare.ll")
        }
    }
    pub(super) fn parse_float(&mut self, t: &Ty, at: usize) -> Result<String> {
        let layout = layout::OptionLayout::new(self.world, t, at)?;
        let ty = &layout.payload;
        let suffix = t.parts().1[0].root();
        let key = format!("parse.{suffix}");
        if self.symbols.insert(key.clone()) {
            self.text_view();
            self.format_runtime = true;
            let rt = format!("eidos_rt_parse_{suffix}");
            self.intrinsic(&rt, ty, "ptr, i64");
            writeln!(
                self.output,
                r#"define internal {} @{key}(ptr %s) {{
  %p = call ptr @text.data(ptr %s)
  %n = call i64 @text.length(ptr %s)
  %value = call {ty} @{rt}(ptr %p, i64 %n)
  %valid = fcmp ord {ty} %value, %value
  br i1 %valid, label %success, label %failure
success:
{}
failure:
{}
}}"#,
                layout.repr,
                layout.success(),
                layout.failure()
            )
            .unwrap();
        }
        Ok(key)
    }

    pub(super) fn parse_int(&mut self, t: &Ty, at: usize) -> Result<()> {
        if !self.symbols.insert("text.parse".into()) {
            return Ok(());
        }
        runtime_ir!(self, "parse_int.ll");
        let result = layout::ty(self.world, t, at)?;
        let some = layout::tag_index(self.world, t, "Some", at)?;
        let none = layout::tag_index(self.world, t, "None", at)?;
        let field = some + 1;
        writeln!(
            self.output,
            r#"define internal {result} @parse.int(ptr %s) {{
  %r = call {{i1,i32}} @text.parse(ptr %s)
  %valid = extractvalue {{i1,i32}} %r, 0
  %value = extractvalue {{i1,i32}} %r, 1
  %tag = select i1 %valid, i32 {some}, i32 {none}
  %tagged = insertvalue {result} zeroinitializer, i32 %tag, 0
  %option = insertvalue {result} %tagged, i32 %value, {field}, 0
  ret {result} %option
}}"#
        )
        .unwrap();
        Ok(())
    }
    pub(super) fn show(&mut self, t: &Ty, at: usize) -> Result<String> {
        let key = format!("show.{}", self.memory_id(t));
        if !self.symbols.insert(key.clone()) {
            return Ok(key);
        }
        let print = self.display(t, at)?;
        let repr = layout::ty(self.world, t, at)?;
        let alloc = self.text_builder(at)?;
        writeln!(
            self.output,
            r#"define internal ptr @{key}({repr} %x) {{
  %sink = alloca %builder
  %initial = call ptr @{alloc}(i64 0)
  store %builder zeroinitializer, ptr %sink
  store ptr %initial, ptr %sink
  call void @{print}(ptr %sink, {repr} %x)
  %s = load ptr, ptr %sink
  ret ptr %s
}}"#
        )
        .unwrap();
        Ok(key)
    }
    pub(super) fn text_builder(&mut self, at: usize) -> Result<String> {
        let (alloc, push) = self.builder(&Ty::name("Array").app(Ty::name("u8")), at)?;
        if self.symbols.insert("write.buffer".into()) {
            writeln!(
                self.output,
                r#"define internal void @write.buffer(ptr %slot, i32 %byte) {{
  %low = trunc i32 %byte to i8
  call {{}} @{push}(ptr %slot, i8 %low)
  ret void
}}"#
            )
            .unwrap()
        }
        Ok(alloc)
    }
    pub(super) fn writer(&mut self) {
        runtime_ir!(self, "digits.ll");
        self.output
            .push_str("define internal void @write.byte(ptr %sink, i32 %byte) {\n");
        if self.symbols.contains("write.buffer") {
            self.output.push_str("  %stdout = icmp eq ptr %sink, null\n  br i1 %stdout, label %print, label %append\nappend:\n  call void @write.buffer(ptr %sink, i32 %byte)\n  ret void\nprint:\n");
        }
        self.output
            .push_str("  call i32 @host.putchar(i32 %byte)\n  ret void\n}\n");
    }
    pub(super) fn print_text(&mut self, key: &str) {
        self.format_runtime = true;
        writeln!(
            self.output,
            r#"declare void @eidos_rt_text(ptr, ptr, ptr, i64)
define internal void @{key}(ptr %sink, ptr %s) {{
  %len = getelementptr %header, ptr %s, i64 1
  %n = load i64, ptr %len, align 1
  %data = getelementptr i64, ptr %len, i64 1
  call void @eidos_rt_text(ptr %sink, ptr @write.byte, ptr %data, i64 %n)
  ret void
}}"#
        )
        .unwrap()
    }
}
