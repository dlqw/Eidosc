//! A scoped Builder points to a stack slot containing an unpublished array.
//! Its capacity can grow during the callback. Publication returns the buffer
//! with its actual initialized length; there is no copy of managed elements.
use super::*;

impl Backend<'_> {
    pub(super) fn builder(&mut self, t: &Ty, at: usize) -> Result<(String, String)> {
        let alloc = self.array_allocator(t, at)?;
        let item = array::element(t, at)?;
        let repr = layout::ty(self.world, item, at)?;
        let id = self.memory_id(t);
        let push = format!("push.{id}");
        if self.symbols.insert(push.clone()) {
            self.symbols.insert("host.resize".into());
            writeln!(
                self.output,
                r#"define internal {{}} @{push}(ptr %slot, {repr} %item) {{
entry:
  %old = load ptr, ptr %slot
  %cap.slot = getelementptr %builder, ptr %slot, i32 0, i32 1
  %cap = load i64, ptr %cap.slot
  %len = getelementptr %header, ptr %old, i64 1
  %n = load i64, ptr %len, align 1
  %full = icmp eq i64 %n, %cap
  br i1 %full, label %grow, label %insert
grow:
  %double = shl i64 %cap, 1
  %empty = icmp eq i64 %cap, 0
  %newcap = select i1 %empty, i64 1, i64 %double
  %overflow = icmp ule i64 %newcap, %cap
  br i1 %overflow, label %fail, label %resize
resize:
  %stride = ptrtoint ptr getelementptr ({repr}, ptr null, i64 1) to i64
  %size = call i64 @array.size(i64 %newcap, i64 %stride)
  %new = call ptr @host.resize(ptr %old, i64 %size)
  %oom = icmp eq ptr %new, null
  br i1 %oom, label %fail, label %save
fail:
  call void @host.abort()
  unreachable
save:
  store ptr %new, ptr %slot
  store i64 %newcap, ptr %cap.slot
  %capacity = getelementptr %header, ptr %new, i32 0, i32 1
  store i64 %newcap, ptr %capacity
  br label %insert
insert:
  %cell = phi ptr [ %old, %entry ], [ %new, %save ]
  %size.slot = getelementptr %header, ptr %cell, i64 1
  %data = getelementptr i64, ptr %size.slot, i64 1
  %addr = getelementptr {repr}, ptr %data, i64 %n
  store {repr} %item, ptr %addr, align 1
  %next = add i64 %n, 1
  store i64 %next, ptr %size.slot, align 1
  ret {{}} zeroinitializer
}}"#
            )
            .unwrap();
        }
        Ok((alloc, push))
    }
    pub(super) fn build_array(&mut self, t: &Ty, at: usize) -> Result<String> {
        let (alloc, _) = self.builder(t, at)?;
        let name = format!("build.{}", self.memory_id(t));
        if self.symbols.insert(name.clone()) {
            writeln!(
                self.output,
                r#"define internal ptr @{name}({{ptr,ptr}} %fill) {{
  %fn = extractvalue {{ptr,ptr}} %fill, 0
  %env = extractvalue {{ptr,ptr}} %fill, 1
  %slot = alloca %builder
  %initial = call ptr @{alloc}(i64 0)
  store %builder zeroinitializer, ptr %slot
  store ptr %initial, ptr %slot
  call {{}} %fn(ptr %env, ptr %slot)
  %array = load ptr, ptr %slot
  ret ptr %array
}}"#
            )
            .unwrap();
        }
        Ok(name)
    }
}
