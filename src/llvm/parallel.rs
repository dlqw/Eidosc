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
        if windows {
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
