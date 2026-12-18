//! Process arguments are copied into owned Text values on each IO call.
//! A library without an Eidos entry point has no command line.
use super::*;

impl Backend<'_> {
    /// These freestanding entry points have no dependency on a hosted runtime.
    /// Keep kernel ABI numbers and register constraints out of Eidos code.
    pub(super) fn os_operation(&mut self, op: &str, at: usize) -> Result<String> {
        let key = format!("os.{op}");
        if !self.symbols.insert(key.clone()) {
            return Ok(key);
        }
        if self.target.contains("windows") || self.target.contains("mingw") {
            let symbol = if op == "Process.id" {
                "GetCurrentProcessId"
            } else {
                "Sleep"
            };
            if !self.symbols.insert(symbol.into()) {
                return Err(unsupported(at, format!("duplicate system import {symbol}")));
            }
            if op == "Process.id" {
                writeln!(
                    self.output,
                    r#"declare i32 @GetCurrentProcessId()
define internal i32 @{key}({{}} %unit) {{
  %pid = call i32 @GetCurrentProcessId()
  ret i32 %pid
}}"#
                )
                .unwrap();
            } else {
                writeln!(
                    self.output,
                    r#"declare void @Sleep(i32)
define internal {{}} @{key}(i32 %ms) {{
entry:
  %infinite = icmp eq i32 %ms, -1
  br i1 %infinite, label %split, label %sleep
split:
  call void @Sleep(i32 -2)
  br label %sleep
sleep:
  %delay = phi i32 [ 1, %split ], [ %ms, %entry ]
  call void @Sleep(i32 %delay)
  ret {{}} zeroinitializer
}}"#
                )
                .unwrap();
            }
        } else if self.target.contains("linux") && !self.target.contains("android") {
            let x86 = self.target.starts_with("x86_64-");
            if op == "Process.id" {
                let call = if x86 {
                    r#"asm sideeffect "syscall", "={rax},0,~{rcx},~{r11},~{memory},~{cc}"(i64 39)"#
                } else {
                    r#"asm sideeffect "svc #0", "={x0},{x8},~{memory},~{cc}"(i64 172)"#
                };
                writeln!(self.output, "define internal i32 @{key}({{}} %unit) {{\n  %raw = call i64 {call}\n  %pid = trunc i64 %raw to i32\n  ret i32 %pid\n}}").unwrap();
            } else {
                let call = if x86 {
                    r#"asm sideeffect "syscall", "={rax},0,{rdi},{rsi},~{rcx},~{r11},~{memory},~{cc}"(i64 35, ptr %time, ptr %time)"#
                } else {
                    r#"asm sideeffect "svc #0", "={x0},{x8},0,{x1},~{memory},~{cc}"(i64 101, ptr %time, ptr %time)"#
                };
                // Linux allows the request and remaining timespec to alias.
                writeln!(
                    self.output,
                    r#"define internal {{}} @{key}(i32 %ms) {{
  %time = alloca [2 x i64], align 8
  %ns = getelementptr i64, ptr %time, i64 1
  %wide = zext i32 %ms to i64
  %seconds = udiv i64 %wide, 1000
  %rem = urem i64 %wide, 1000
  %nanos = mul i64 %rem, 1000000
  store i64 %seconds, ptr %time
  store i64 %nanos, ptr %ns
  br label %sleep
sleep:
  %status = call i64 {call}
  %interrupted = icmp eq i64 %status, -4
  br i1 %interrupted, label %sleep, label %done
done:
  ret {{}} zeroinitializer
}}"#
                )
                .unwrap();
            }
        } else {
            return Err(unsupported(
                at,
                format!("{op} requires a supported OS target"),
            ));
        }
        Ok(key)
    }

    pub(super) fn entry_point(&mut self, target: &str, body: &str) {
        if self.standalone {
            self.output
                .push_str("define i32 @eidos_main(i32 %argc, ptr %argv) {\n");
            if self.symbols.contains("process.args") {
                self.output.push_str("  store i32 %argc, ptr @process.count\n  store ptr %argv, ptr @process.vector\n");
            }
            self.output.push_str(body);
            return;
        }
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
            if action.has_status() {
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
