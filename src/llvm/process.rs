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
    pub(super) fn host_word(&mut self, name: &str, result: &Ty, at: usize) -> Result<String> {
        let (key, host, params, args) = if name == "Random.systemSeed" {
            ("process.seed", "eidos_rt_seed", "", "")
        } else {
            (
                "process.clock",
                "eidos_rt_clock",
                "i32, ",
                "i32 %monotonic, ",
            )
        };
        let actual = match name {
            "Clock.monotonicNanos" => "i32 1",
            "Clock.unixMillis" => "i32 0",
            _ => "",
        };
        if self.symbols.insert(key.into()) {
            self.format_runtime = true;
            let out = layout::OptionLayout::new(self.world, result, at)?;
            writeln!(
                self.output,
                r#"declare i32 @{host}({params}ptr)
define internal {} @{key}({}) {{
  %slot = alloca i64, align 8
  %status = call i32 @{host}({args}ptr %slot)
  %ok = icmp ne i32 %status, 0
  br i1 %ok, label %success, label %failure
success:
  %value = load i64, ptr %slot, align 8
{}
failure:
{}
}}"#,
                out.repr,
                args.trim_end_matches(", "),
                out.success(),
                out.failure()
            )
            .unwrap();
        }
        Ok(format!("@{key}({actual})"))
    }
    pub(super) fn system_operation(
        &mut self,
        name: &str,
        result: &Ty,
        at: usize,
    ) -> Result<String> {
        use crate::system::{Action, ERRORS};
        let action = Action::named(name).ok_or_else(|| unsupported(at, name))?;
        let key = format!("system.{name}");
        if !self.symbols.insert(key.clone()) {
            return Ok(key);
        }
        self.format_runtime = true;
        self.text_storage(at)?;
        let alloc = self.text_builder(at)?;
        if self.symbols.insert("system.runtime".into()) {
            self.output
                .push_str("declare i32 @eidos_rt_system(i32, ptr, i64, ptr, ptr, ptr)\n");
        }
        let out = layout::ResultLayout::new(self.world, result, at)?;
        let repr = &out.repr;
        let error = &out.error;
        let failure = out.wrap(false, "%error", "failed");
        let success = out.wrap(
            true,
            if action == Action::Run {
                "%code"
            } else if action.has_text() {
                "%value"
            } else {
                "zeroinitializer"
            },
            "success",
        );
        let (param, start, close) = if action == Action::Current {
            (
                "{} %unit",
                "  %data = alloca i8\n  %len = add i64 0, 0\n",
                "",
            )
        } else {
            (
                "ptr %input",
                "  %len = call i64 @text.length(ptr %input)\n  %data = call ptr @text.data(ptr %input)\n",
                "  %drop.input = call ptr @rc.release(ptr %input, ptr null)\n  call void @rc.drain(ptr %drop.input)\n",
            )
        };
        let mut mapping = String::new();
        let mut previous =
            layout::tag_index(self.world, result.parts().1[0], "System.Other", at)?.to_string();
        for (index, reason) in ERRORS.iter().enumerate() {
            let tag = layout::tag_index(
                self.world,
                result.parts().1[0],
                &format!("System.{reason}"),
                at,
            )?;
            let status = index + 1;
            writeln!(mapping,"  %is{status} = icmp eq i32 %status, {status}\n  %tag{status} = select i1 %is{status}, i32 {tag}, i32 {previous}").unwrap();
            previous = format!("%tag{status}");
        }
        let (sink, finish, discard) = if action.has_text() {
            (
                format!(
                    "  %sink = alloca %builder\n  %initial = call ptr @{alloc}(i64 0)\n  store %builder zeroinitializer, ptr %sink\n  store ptr %initial, ptr %sink\n"
                ),
                "  %value = load ptr, ptr %sink\n",
                "  %discard = call ptr @rc.release(ptr %value, ptr null)\n  call void @rc.drain(ptr %discard)\n",
            )
        } else {
            ("  %sink = alloca i8\n".to_string(), "", "")
        };
        writeln!(self.output,r#"define internal {repr} @{key}({param}) {{
{start}{sink}  %result = alloca i64, align 8
  %status = call i32 @eidos_rt_system(i32 {}, ptr %data, i64 %len, ptr %sink, ptr @write.buffer, ptr %result)
{close}{finish}  %ok = icmp eq i32 %status, 0
  br i1 %ok, label %done, label %failure
done:
  %code = load i64, ptr %result, align 8
{success}
  ret {repr} %success
failure:
{discard}{mapping}  %error = insertvalue {error} zeroinitializer, i32 {previous}, 0
{failure}
  ret {repr} %failed
}}"#,action as u32).unwrap();
        Ok(key)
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
