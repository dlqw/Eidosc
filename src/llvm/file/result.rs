//! Structured file failures. The runtime returns small status codes. Map
//! those to the actual File.Error layout before exposing them to Eidos.
use super::*;
use layout::ResultLayout;

impl Backend<'_> {
    pub(super) fn try_file_operation(
        &mut self,
        name: &str,
        key: &str,
        result: &Ty,
        at: usize,
    ) -> Result<()> {
        if self.symbols.insert("file.try.runtime".into()) {
            self.output.push_str("declare ptr @eidos_rt_try_open(ptr, i64, i32, ptr)\ndeclare i32 @eidos_rt_try_close(ptr)\ndeclare i64 @eidos_rt_valid_prefix(ptr, i64)\n");
        }
        let out = ResultLayout::new(self.world, result, at)?;
        let repr = &out.repr;
        let error = &out.error;
        let tag = |name| layout::tag_index(self.world, result.parts().1[0], name, at);
        let failure = out.wrap(false, "%error", "failed");
        match name {
            "File.tryWriteText" | "File.tryWriteBytes" => {
                let code = tag("File.WriteFailed")?;
                let success = out.wrap(true, "zeroinitializer", "written");
                writeln!(
                    self.output,
                    r#"define internal {repr} @{key}(ptr %file, ptr %text) {{
  %size = getelementptr %header, ptr %text, i64 1
  %n = load i64, ptr %size, align 1
  %data = getelementptr i64, ptr %size, i64 1
  %status = call i32 @eidos_rt_write(ptr %file, ptr %data, i64 %n)
  %ok = icmp ne i32 %status, 0
  br i1 %ok, label %success, label %failure
success:
{success}
  ret {repr} %written
failure:
  %error = insertvalue {error} zeroinitializer, i32 {code}, 0
{failure}
  ret {repr} %failed
}}"#
                )
                .unwrap();
            }
            "File.tryReadText" | "File.tryReadBytes" => {
                let text = name == "File.tryReadText";
                let failed = tag("File.ReadFailed")?;
                let invalid = tag("File.InvalidCount")?;
                let utf8 = tag("File.InvalidUtf8")?;
                let success = out.wrap(true, "%value", "read");
                let (args, limit) = if text {
                    ("", "9223372036854775807")
                } else {
                    (", i64 %count", "%count")
                };
                self.reader(at)?;
                writeln!(
                    self.output,
                    r#"define internal {repr} @{key}(ptr %file{args}) {{
  %value = call ptr @file.read(ptr %file, i64 {limit}, ptr null)
  %ok = icmp ne ptr %value, null
  br i1 %ok, label %inspect, label %failure
failure:
  %negative = icmp slt i64 {limit}, 0
  %code = select i1 %negative, i32 {invalid}, i32 {failed}
  %error = insertvalue {error} zeroinitializer, i32 %code, 0
{failure}
  ret {repr} %failed
inspect:"#
                )
                .unwrap();
                if text {
                    let bad = out.wrap(false, "%invalid", "bad");
                    writeln!(
                        self.output,
                        r#"  %n = call i64 @text.length(ptr %value)
  %data = call ptr @text.data(ptr %value)
  %pos = call i64 @eidos_rt_valid_prefix(ptr %data, i64 %n)
  %valid = icmp eq i64 %pos, %n
  br i1 %valid, label %success, label %malformed
malformed:
  %work = call ptr @rc.release(ptr %value, ptr null)
  call void @rc.drain(ptr %work)
  %invalid.tag = insertvalue {error} zeroinitializer, i32 {utf8}, 0
  %invalid = insertvalue {error} %invalid.tag, i64 %pos, {}, 0
{bad}
  ret {repr} %bad
success:"#,
                        utf8 + 1
                    )
                    .unwrap();
                }
                writeln!(self.output, "{success}\n  ret {repr} %read\n}}").unwrap();
            }
            "File.tryWithRead" | "File.tryWithWrite" | "File.tryWithCreate"
            | "File.tryWithLock" => {
                let mode = match name {
                    "File.tryWithRead" => 0,
                    "File.tryWithWrite" => 1,
                    "File.tryWithLock" => 3,
                    _ => 2,
                };
                let close = tag("File.CloseFailed")?;
                let open = tag("File.OpenFailed")?;
                let mut mapping = String::new();
                let mut previous = open.to_string();
                for (index, variant) in [
                    "File.InvalidPath",
                    "File.NotFound",
                    "File.AlreadyExists",
                    "File.PermissionDenied",
                ]
                .into_iter()
                .enumerate()
                {
                    let status = index + 1;
                    writeln!(mapping,"  %is{status} = icmp eq i32 %status, {status}\n  %tag{status} = select i1 %is{status}, i32 {}, i32 {previous}",tag(variant)?).unwrap();
                    previous = format!("%tag{status}");
                }
                let mut drop_result = String::new();
                self.reference(&mut drop_result, result, "%returned", false, at)?;
                writeln!(
                    self.output,
                    r#"define internal {repr} @{key}(ptr %path, {{ptr,ptr}} %callback) {{
  %env = extractvalue {{ptr,ptr}} %callback, 1
  %slot = alloca i32
  %size = getelementptr %header, ptr %path, i64 1
  %n = load i64, ptr %size, align 1
  %data = getelementptr i64, ptr %size, i64 1
  %file = call ptr @eidos_rt_try_open(ptr %data, i64 %n, i32 {mode}, ptr %slot)
  %work = call ptr @rc.release(ptr %path, ptr null)
  call void @rc.drain(ptr %work)
  %opened = icmp ne ptr %file, null
  br i1 %opened, label %use, label %unopened
unopened:
  %pending = call ptr @rc.release(ptr %env, ptr null)
  call void @rc.drain(ptr %pending)
  %status = load i32, ptr %slot
{mapping}  br label %failure
use:
  %fn = extractvalue {{ptr,ptr}} %callback, 0
  %returned = call {repr} %fn(ptr %env, ptr %file)
  %closed = call i32 @eidos_rt_try_close(ptr %file)
  %close.failed = icmp eq i32 %closed, 0
  %returned.tag = extractvalue {repr} %returned, 0
  %ok = icmp eq i32 %returned.tag, {}
  %override = and i1 %close.failed, %ok
  br i1 %override, label %discard, label %done
done:
  ret {repr} %returned
discard:
{drop_result}  br label %failure
failure:
  %code = phi i32 [ {previous}, %unopened ], [ {close}, %discard ]
  %error = insertvalue {error} zeroinitializer, i32 %code, 0
{failure}
  ret {repr} %failed
}}"#,
                    out.ok
                )
                .unwrap();
            }
            _ => return Err(unsupported(at, name)),
        }
        Ok(())
    }

    pub(in crate::llvm) fn try_fold_bytes(
        &mut self,
        result: &Ty,
        callback: Option<&callback::Callback>,
        at: usize,
    ) -> Result<String> {
        let indirect = callback::Callback::indirect();
        let cb = callback.unwrap_or(&indirect);
        let callback::Callback {
            repr: closure,
            setup,
            retain,
            release,
            ..
        } = cb;
        let out = ResultLayout::new(self.world, result, at)?;
        let repr = &out.repr;
        let acc = &out.payload;
        let error = &out.error;
        let name = cb.check(self, &[acc, "ptr"], repr, at)?;
        let key = format!("file.try.fold.{}{name}", self.memory_id(result));
        if !self.symbols.insert(key.clone()) {
            return Ok(key);
        }
        self.reader(at)?;
        let mut drop_acc = String::new();
        self.reference(&mut drop_acc, result.parts().1[1], "%acc", false, at)?;
        let step = cb.fold_step_returning(acc, "ptr", repr);
        let release_chunk = "  %last = call ptr @rc.release(ptr %value, ptr null)\n  call void @rc.drain(ptr %last)\n";
        let (prior, abort) = if cb.borrows_item {
            ("%value", release_chunk.replace("%last", "%aborted"))
        } else {
            ("null", String::new())
        };
        let invalid = layout::tag_index(self.world, result.parts().1[0], "File.InvalidCount", at)?;
        let read = layout::tag_index(self.world, result.parts().1[0], "File.ReadFailed", at)?;
        let success = out.wrap(true, "%acc", "complete");
        let failure = out.wrap(false, "%error", "failed");
        writeln!(
            self.output,
            r#"define internal {repr} @{key}(ptr %file, i64 %count, {closure} %f, {acc} %init) {{
entry:
{setup}  %positive = icmp sgt i64 %count, 0
  br label %test
test:
  %acc = phi {acc} [ %init, %entry ], [ %next, %continue ]
  %prior = phi ptr [ null, %entry ], [ {prior}, %continue ]
  br i1 %positive, label %read, label %failure
read:
  %value = call ptr @file.read(ptr %file, i64 %count, ptr %prior)
  %missing = icmp eq ptr %value, null
  br i1 %missing, label %failure, label %inspect
inspect:
  %n = call i64 @text.length(ptr %value)
  %empty = icmp eq i64 %n, 0
  br i1 %empty, label %eof, label %step
step:
{retain}{step}
  %tag = extractvalue {repr} %result, 0
  %ok = icmp eq i32 %tag, {}
  br i1 %ok, label %continue, label %abort
continue:
  %next = extractvalue {repr} %result, {}, 0
  br label %test
abort:
{abort}  br label %done
eof:
{release_chunk}{success}
  br label %done
failure:
  %code = select i1 %positive, i32 {read}, i32 {invalid}
  %error = insertvalue {error} zeroinitializer, i32 %code, 0
{failure}
{drop_acc}  br label %done
done:
  %outcome = phi {repr} [ %failed, %failure ], [ %complete, %eof ], [ %result, %abort ]
{release}  ret {repr} %outcome
}}"#,
            out.ok,
            out.ok + 1
        )
        .unwrap();
        Ok(key)
    }
}
