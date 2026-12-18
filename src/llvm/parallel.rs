//! Scoped fork/join. Both callbacks are pure and already evaluated when the
//! call begins. The worker owns the left callback, the caller owns the right.
use super::*;

impl Backend<'_> {
    pub(super) fn join(&mut self, t: &Ty, at: usize) -> Result<String> {
        let Ty::Tuple(fields) = t else {
            return Err(unsupported(at, "expected a parallel pair"));
        };
        let [a, b] = fields.as_slice() else {
            return Err(unsupported(at, "expected a parallel pair"));
        };
        let left = layout::ty(self.world, a, at)?;
        let right = layout::ty(self.world, b, at)?;
        let out = layout::ty(self.world, t, at)?;
        let name = format!("parallel.join.{}", self.memory_id(t));
        if !self.symbols.insert(name.clone()) {
            return Ok(name);
        }
        self.ensure_rc();
        let windows = self.emit_thread_runtime(at)?;
        let (status, success) = if windows {
            ("i32", "0")
        } else {
            ("ptr", "null")
        };
        let ctx = format!("{{{{ptr, ptr}}, {left}}}");
        writeln!(
            self.output,
            r#"define internal {status} @{name}.worker(ptr %ctx) {{
  %closure = load {{ptr, ptr}}, ptr %ctx
  %entry = extractvalue {{ptr, ptr}} %closure, 0
  %env = extractvalue {{ptr, ptr}} %closure, 1
  %answer = call {left} %entry(ptr %env, {{}} zeroinitializer)
  %dest = getelementptr {ctx}, ptr %ctx, i32 0, i32 1
  store {left} %answer, ptr %dest
  ret {status} {success}
}}

define internal {out} @{name}({{ptr, ptr}} %left, {{ptr, ptr}} %right) {{
entry:
  %ctx = alloca {ctx}
  store {{ptr, ptr}} %left, ptr %ctx
  %root = extractvalue {{ptr, ptr}} %left, 1
  %thread = call ptr @parallel.start(ptr @{name}.worker, ptr %ctx, ptr %root)
  %started = icmp ne ptr %thread, null
  br i1 %started, label %caller, label %local
local:
  call {status} @{name}.worker(ptr %ctx)
  br label %caller
caller:
  %fn = extractvalue {{ptr, ptr}} %right, 0
  %env = extractvalue {{ptr, ptr}} %right, 1
  %b = call {right} %fn(ptr %env, {{}} zeroinitializer)
  br i1 %started, label %wait, label %finish
wait:
  call void @parallel.wait(ptr %thread)
  call void @parallel.release()
  br label %finish
finish:
  %dest = getelementptr {ctx}, ptr %ctx, i32 0, i32 1
  %a = load {left}, ptr %dest
  %partial = insertvalue {out} zeroinitializer, {left} %a, 0
  %pair = insertvalue {out} %partial, {right} %b, 1
  ret {out} %pair
}}"#
        )
        .unwrap();
        Ok(name)
    }

    fn emit_thread_runtime(&mut self, at: usize) -> Result<bool> {
        let windows = self.target.contains("windows") || self.target.contains("mingw");
        if !self.symbols.insert("parallel.start".into()) {
            return Ok(windows);
        }
        runtime_ir!(self, "parallel_budget.ll");
        if self.standalone {
            runtime_ir!(self, "parallel_standalone.ll");
        } else if windows {
            runtime_ir!(self, "parallel_windows.ll");
        } else {
            if self.target.contains("apple") || self.target.contains("freebsd") {
                runtime_ir!(self, "parallel_sysctl.ll")
            } else if self.target.contains("linux") || self.target.contains("android") {
                runtime_ir!(self, "parallel_linux.ll")
            } else {
                return Err(unsupported(
                    at,
                    format!("no thread ABI for {}", self.target),
                ));
            };
            runtime_ir!(self, "parallel_posix.ll");
        }
        Ok(windows)
    }
}

impl Backend<'_> {
    pub(super) fn async_operation(&mut self, op: &str, sig: &Ty, at: usize) -> Result<String> {
        self.ensure_rc();
        let (args, result) = sig.split(self.world.names[op].arity);
        let name = format!("{op}.{}", self.memory_id(sig));
        if !self.symbols.insert(name.clone()) {
            return Ok(name);
        }
        if matches!(op, "Async.word" | "Async.park") {
            self.format_runtime = true;
            // The shared payload follows the RC header and the lock word.
            // Both operations borrow the cell across the native call.
            let (ty, params, call, ret) = if op == "Async.word" {
                self.intrinsic("eidos_rt_atomic", "i64", "ptr, i32, i64, i64");
                (
                    "i64",
                    "i32 %op, i64 %x, i64 %y",
                    "%old = call i64 @eidos_rt_atomic(ptr %p, i32 %op, i64 %x, i64 %y)",
                    "i64 %old",
                )
            } else {
                self.intrinsic("eidos_rt_wait_word", "void", "ptr, i64, i32");
                (
                    "{}",
                    "i64 %seen, i32 %ms",
                    "call void @eidos_rt_wait_word(ptr %p, i64 %seen, i32 %ms)",
                    "{} zeroinitializer",
                )
            };
            writeln!(
                self.output,
                r#"define internal {ty} @{name}(ptr %cell, {params}) {{
  %p = getelementptr {{%header, i64, i64}}, ptr %cell, i32 0, i32 2
  {call}
  ret {ret}
}}"#
            )
            .unwrap();
            return Ok(name);
        }
        if op == "Async.pause" {
            self.format_runtime = true;
            self.intrinsic("eidos_rt_pause", "void", "");
            writeln!(
                self.output,
                r#"define internal {{}} @{name}({{}} %unit) {{
  call void @eidos_rt_pause()
  ret {{}} zeroinitializer
}}"#
            )
            .unwrap();
            return Ok(name);
        }
        if op == "Async.fork" {
            self.async_fork(&name, &result, at)?;
            return Ok(name);
        }
        if self.symbols.insert("async.publish".into()) {
            self.output.push_str(
                r#"define internal ptr @async.publish(ptr %edge, ptr %rest) {
  call void @rc.publish(ptr %edge)
  ret ptr %rest
}
"#,
            );
        }
        let initial = op == "Async.create";
        let item = if initial {
            &args[0]
        } else {
            args[0].parts().1[0]
        };
        let state = layout::ty(self.world, item, at)?;
        let storage = Ty::Tuple(vec![Ty::name("usize"), item.clone()]);
        let repr = layout::ty(self.world, &storage, at)?;
        let visit = self.destructor(&storage, None, at)?;
        if initial {
            writeln!(
                self.output,
                r#"define internal ptr @{name}({state} %value) {{
  %size = ptrtoint ptr getelementptr ({{%header, {repr}}}, ptr null, i64 1) to i64
  %cell = call ptr @rc.allocate(ptr null, i64 %size, ptr @{visit})
  %base = getelementptr %header, ptr %cell, i64 1
  %data = insertvalue {repr} zeroinitializer, {state} %value, 1
  store {repr} %data, ptr %base, align 1
  call void @rc.publish(ptr %cell)
  ret ptr %cell
}}"#
            )
            .unwrap();
        } else {
            let answer = layout::ty(self.world, &result, at)?;
            let pair = format!("{{{state},{answer}}}");
            let (lock, unlock) = if self.standalone {
                self.intrinsic("eidos_lock", "void", "ptr");
                self.intrinsic("eidos_unlock", "void", "ptr");
                (
                    "call void @eidos_lock(ptr %base)",
                    "call void @eidos_unlock(ptr %base)",
                )
            } else {
                (
                    r#"br label %lock
lock:
  %prior = cmpxchg ptr %base, i64 0, i64 1 acquire monotonic, align 8
  %held = extractvalue {i64,i1} %prior, 1
  br i1 %held, label %change, label %lock
change:"#,
                    "store atomic i64 0, ptr %base release, align 8",
                )
            };
            // The caller transfers its reference to the adapter. The pure
            // transition consumes the old state and closure exactly once.
            // Publish new edges before unlocking: a cell marked as shared
            // at construction is skipped by subsequent publication walks.
            writeln!(
                self.output,
                r#"define internal {answer} @{name}(ptr %cell, {{ptr,ptr}} %f) {{
entry:
  %base = getelementptr %header, ptr %cell, i64 1
  %slot = getelementptr {repr}, ptr %base, i32 0, i32 1
  %code = extractvalue {{ptr,ptr}} %f, 0
  %env = extractvalue {{ptr,ptr}} %f, 1
  {lock}
  %old = load {state}, ptr %slot, align 1
  %both = call {pair} %code(ptr %env, {state} %old)
  %next = extractvalue {pair} %both, 0
  %result = extractvalue {pair} %both, 1
  store {state} %next, ptr %slot, align 1
  call ptr @{visit}(ptr %cell, ptr null, ptr @async.publish)
  {unlock}
  %dead = call ptr @rc.release(ptr %cell,ptr null)
  call void @rc.drain(ptr %dead)
  ret {answer} %result
}}"#
            )
            .unwrap();
        }
        Ok(name)
    }

    fn async_fork(&mut self, name: &str, result: &Ty, at: usize) -> Result<()> {
        let out = layout::OptionLayout::new(self.world, result, at)?;
        let windows = self.emit_thread_runtime(at)?;
        let (status, zero) = if windows {
            ("i32", "0")
        } else {
            ("ptr", "null")
        };
        // Unlike a pure join, these branches can wait on each other. A
        // failed launch must not silently turn into sequential execution.
        writeln!(
            self.output,
            r#"define internal {status} @{name}.worker(ptr %ctx) {{
  %worker = load {{ptr,ptr}}, ptr %ctx
  %code = extractvalue {{ptr,ptr}} %worker, 0
  %env = extractvalue {{ptr,ptr}} %worker, 1
  call {{}} %code(ptr %env, {{}} zeroinitializer)
  ret {status} {zero}
}}

define internal {} @{name}({{ptr,ptr}} %worker, {{ptr,ptr}} %body) {{
  %ctx = alloca {{ptr,ptr}}
  store {{ptr,ptr}} %worker, ptr %ctx
  %root = extractvalue {{ptr,ptr}} %worker, 1
  %env = extractvalue {{ptr,ptr}} %body, 1
  call void @rc.publish(ptr %root)
  %thread = call ptr @parallel.launch(ptr @{name}.worker, ptr %ctx)
  %started = icmp ne ptr %thread, null
  br i1 %started, label %run, label %failed
run:
  %code = extractvalue {{ptr,ptr}} %body, 0
  %value = call {} %code(ptr %env, {{}} zeroinitializer)
  call void @parallel.wait(ptr %thread)
{}
failed:
  %a = call ptr @rc.release(ptr %root, ptr null)
  %b = call ptr @rc.release(ptr %env, ptr %a)
  call void @rc.drain(ptr %b)
{}
}}"#,
            out.repr,
            out.payload,
            out.success(),
            out.failure()
        )
        .unwrap();
        Ok(())
    }
}
