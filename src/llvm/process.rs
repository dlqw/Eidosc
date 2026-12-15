//! Process arguments are copied into owned Text values on each IO call.
//! A library without an Eidos entry point has no command line.
use super::*;

impl Backend<'_> {
    pub(super) fn entry_point(&mut self, target: &str, body: &str) {
        if self.symbols.contains("process.args") {
            let wide = target.contains("windows") || target.contains("mingw");
            let entry = if wide { "wmain" } else { "main" };
            writeln!(self.output, "define i32 @{entry}(i32 %argc, ptr %argv) {{").unwrap();
            self.output.push_str(
                "  store i32 %argc, ptr @process.count\n  store ptr %argv, ptr @process.vector\n",
            );
        } else {
            self.output.push_str("define i32 @main() {\n");
        }
        self.output.push_str(body);
    }
    pub(super) fn arguments(&mut self, at: usize) -> Result<()> {
        if !self.symbols.insert("process.args".into()) {
            return Ok(());
        }
        self.format_runtime = true;
        let alloc = self.array_allocator(&Ty::name("Array").app(Ty::name("Text")), at)?;
        let text = self.text_builder(at)?;
        writeln!(
            self.output,
            r#"@process.count = internal global i32 0
@process.vector = internal global ptr null
declare void @eidos_rt_arg(ptr, ptr, ptr)
define internal ptr @process.args() {{
entry:
  %sink = alloca %builder
  %argc = load i32, ptr @process.count
  %argv = load ptr, ptr @process.vector
  %present = icmp sgt i32 %argc, 0
  %tail = sub i32 %argc, 1
  %count = select i1 %present, i32 %tail, i32 0
  %n = zext i32 %count to i64
  %xs = call ptr @{alloc}(i64 %n)
  %len = getelementptr %header, ptr %xs, i64 1
  %data = getelementptr i64, ptr %len, i64 1
  br label %test
test:
  %i = phi i64 [ 0, %entry ], [ %next, %copy ]
  %end = icmp eq i64 %i, %n
  br i1 %end, label %done, label %copy
copy:
  %next = add i64 %i, 1
  %addr = getelementptr ptr, ptr %argv, i64 %next
  %arg = load ptr, ptr %addr
  %initial = call ptr @{text}(i64 0)
  store %builder zeroinitializer, ptr %sink
  store ptr %initial, ptr %sink
  call void @eidos_rt_arg(ptr %sink, ptr @write.buffer, ptr %arg)
  %s = load ptr, ptr %sink
  %dest = getelementptr ptr, ptr %data, i64 %i
  store ptr %s, ptr %dest, align 1
  br label %test
done:
  ret ptr %xs
}}"#
        )
        .unwrap();
        Ok(())
    }
}
