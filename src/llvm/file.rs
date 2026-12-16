//! The callback consumes its environment only if the open succeeds. Every
//! normal return, including propagation through ?, closes the handle here.
use super::*;

use layout::OptionLayout;
mod result;

impl Backend<'_> {
    pub(super) fn file_operation(&mut self, name: &str, result: &Ty, at: usize) -> Result<String> {
        let key = format!("file.{name}.{}", self.memory_id(result));
        if !self.symbols.insert(key.clone()) {
            return Ok(key);
        }
        self.ensure_rc();
        self.format_runtime = true;
        if self.symbols.insert("file.runtime".into()) {
            self.output.push_str("declare ptr @eidos_rt_open(ptr, i64, i32)\ndeclare void @eidos_rt_close(ptr)\ndeclare i32 @eidos_rt_write(ptr, ptr, i64)\n");
        }
        if name.starts_with("File.try") {
            self.try_file_operation(name, &key, result, at)?;
            return Ok(key);
        }
        match name {
            "File.writeText" | "File.writeBytes" => writeln!(
                self.output,
                r#"define internal i1 @{key}(ptr %file, ptr %text) {{
  %size = getelementptr %header, ptr %text, i64 1
  %n = load i64, ptr %size, align 1
  %data = getelementptr i64, ptr %size, i64 1
  %status = call i32 @eidos_rt_write(ptr %file, ptr %data, i64 %n)
  %ok = icmp ne i32 %status, 0
  ret i1 %ok
}}"#
            )
            .unwrap(),
            "File.readText" | "File.readBytes" => {
                self.read_file(&key, result, name == "File.readText", at)?
            }
            "File.withRead" | "File.withWrite" | "File.withCreate" => self.file_scope(
                &key,
                &OptionLayout::new(self.world, result, at)?,
                match name {
                    "File.withRead" => 0,
                    "File.withWrite" => 1,
                    _ => 2,
                },
            ),
            _ => return Err(unsupported(at, name)),
        }
        Ok(key)
    }
    fn reader(&mut self, at: usize) -> Result<()> {
        self.format_runtime = true;
        if self.symbols.insert("file.read".into()) {
            self.text_storage(at)?;
            self.symbols.insert("host.resize".into());
            self.intrinsic("llvm.umin.i64", "i64", "i64, i64");
            runtime_ir!(self, "file_read.ll");
        }
        Ok(())
    }
    fn read_file(&mut self, key: &str, result: &Ty, text: bool, at: usize) -> Result<()> {
        self.reader(at)?;
        let out = OptionLayout::new(self.world, result, at)?;
        let repr = &out.repr;
        let (args, limit, success) = if text {
            let decode = self.text_operation("Text.fromBytes", result, at)?;
            (
                "",
                "9223372036854775807",
                format!("  %text = call {repr} @{decode}(ptr %value)\n  ret {repr} %text"),
            )
        } else {
            (", i32 %count", "%limit", out.success())
        };
        writeln!(
            self.output,
            "define internal {repr} @{key}(ptr %file{args}) {{"
        )
        .unwrap();
        if !text {
            self.output.push_str("  %limit = sext i32 %count to i64\n");
        }
        writeln!(
            self.output,
            r#"  %value = call ptr @file.read(ptr %file, i64 {limit},ptr null)
  %ok = icmp ne ptr %value, null
  br i1 %ok, label %success, label %failure
success:
{success}
failure:
{}
}}"#,
            out.failure()
        )
        .unwrap();
        Ok(())
    }
    pub(super) fn fold_bytes(
        &mut self,
        result: &Ty,
        callback: Option<&callback::Callback>,
        at: usize,
    ) -> Result<String> {
        let indirect = callback::Callback::indirect();
        let cb = callback.unwrap_or(&indirect);
        let callback::Callback {
            repr,
            setup,
            retain,
            release,
            ..
        } = cb;
        let out = OptionLayout::new(self.world, result, at)?;
        let acc = &out.payload;
        let name = cb.check(self, &[acc, "ptr"], acc, at)?;
        let key = format!("file.fold.{}{name}", self.memory_id(result));
        if !self.symbols.insert(key.clone()) {
            return Ok(key);
        }
        self.reader(at)?;
        let mut drop_acc = String::new();
        self.reference(&mut drop_acc, result.parts().1[0], "%acc", false, at)?;
        let step = cb.fold_step(acc, "ptr");
        // A consuming step may return the entire chunk as part of its
        // accumulator. Only a borrowed chunk may be filled again.
        let prior = if cb.borrows_item { "%value" } else { "null" };
        let success = out.success_with("%acc");
        writeln!(
            self.output,
            r#"define internal {} @{key}(ptr %file, i32 %count, {repr} %f, {acc} %init) {{
entry:
{setup}  %positive = icmp sgt i32 %count, 0
  %limit = zext i32 %count to i64
  br label %test
test:
  %acc = phi {acc} [ %init, %entry ], [ %result, %step ]
  %prior = phi ptr [ null, %entry ], [ {prior}, %step ]
  br i1 %positive, label %read, label %done
read:
  %value = call ptr @file.read(ptr %file, i64 %limit, ptr %prior)
  %failed = icmp eq ptr %value, null
  br i1 %failed, label %done, label %inspect
inspect:
  %n = call i64 @text.length(ptr %value)
  %empty = icmp eq i64 %n, 0
  br i1 %empty, label %eof, label %step
step:
{retain}{step}
  br label %test
eof:
  %last = call ptr @rc.release(ptr %value, ptr null)
  call void @rc.drain(ptr %last)
  br label %done
done:
  %ok = phi i1 [ false, %test ], [ false, %read ], [ true, %eof ]
{release}  br i1 %ok, label %success, label %failure
success:
{success}
failure:
{drop_acc}{}
}}"#,
            out.repr,
            out.failure()
        )
        .unwrap();
        Ok(key)
    }
    fn file_scope(&mut self, key: &str, out: &OptionLayout, mode: u8) {
        writeln!(
            self.output,
            r#"define internal {} @{key}(ptr %path, {{ptr,ptr}} %callback) {{
  %env = extractvalue {{ptr,ptr}} %callback, 1
  %size = getelementptr %header, ptr %path, i64 1
  %n = load i64, ptr %size, align 1
  %data = getelementptr i64, ptr %size, i64 1
  %file = call ptr @eidos_rt_open(ptr %data, i64 %n, i32 {})
  %work = call ptr @rc.release(ptr %path, ptr null)
  call void @rc.drain(ptr %work)
  %opened = icmp ne ptr %file, null
  br i1 %opened, label %use, label %failure
use:
  %fn = extractvalue {{ptr,ptr}} %callback, 0
  %value = call {} %fn(ptr %env, ptr %file)
  call void @eidos_rt_close(ptr %file)
{}
failure:
  %pending = call ptr @rc.release(ptr %env, ptr null)
  call void @rc.drain(ptr %pending)
{}
}}"#,
            out.repr,
            mode,
            out.payload,
            out.success(),
            out.failure()
        )
        .unwrap();
    }
}
