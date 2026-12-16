//! Persistent updates consume an array. Only shared arrays copy their
//! elements. A unique append can reuse the same growable buffer as push.
use super::*;

impl Backend<'_> {
    // On a shared replacement leave the old slot empty. No reference to
    // the overwritten value is acquired. A zeroed managed field is safe
    // to release, just like an inactive union payload. Appends skip no slot.
    fn editable(&mut self, t: &Ty, at: usize) -> Result<String> {
        let name = format!("array.editable.{}", self.memory_id(t));
        if !self.symbols.insert(name.clone()) {
            return Ok(name);
        }
        let alloc = self.array_allocator(t, at)?;
        let item = array::element(t, at)?;
        let repr = layout::ty(self.world, item, at)?;
        let copy = self.copy_elements(item, &repr, at)?;
        writeln!(
            self.output,
            r#"define internal ptr @{name}(ptr %xs, i64 %skip) {{
entry:
  %rc = call i64 @rc.count(ptr %xs)
  %unique = icmp eq i64 %rc, 1
  br i1 %unique, label %reuse, label %shared
reuse:
  ret ptr %xs
shared:
  %len = getelementptr %header, ptr %xs, i64 1
  %n = load i64, ptr %len, align 1
  %new = call ptr @{alloc}(i64 %n)
  %size = getelementptr %header, ptr %new, i64 1
  %source = getelementptr i64, ptr %len, i64 1
  %target = getelementptr i64, ptr %size, i64 1
{copy}
  %work = call ptr @rc.release(ptr %xs, ptr null)
  call void @rc.drain(ptr %work)
  ret ptr %new
}}"#
        )
        .unwrap();
        Ok(name)
    }
    fn copy_elements(&mut self, item: &Ty, repr: &str, at: usize) -> Result<String> {
        let mut retain = String::new();
        self.reference(&mut retain, item, "%value", true, at)?;
        if retain.is_empty() {
            // The allocator has checked n * stride. The new allocation
            // never aliases the input. There are no child references.
            self.intrinsic("llvm.memcpy.p0.p0.i64", "void", "ptr, ptr, i64, i1 immarg");
            return Ok(format!(
                r#"  %stride = ptrtoint ptr getelementptr ({repr}, ptr null, i64 1) to i64
  %bytes = mul i64 %n, %stride
  call void @llvm.memcpy.p0.p0.i64(ptr %target, ptr %source, i64 %bytes, i1 false)"#
            ));
        }
        Ok(format!(
            r#"  br label %test
test:
  %i = phi i64 [ 0, %shared ], [ %next, %write ]
  %done = icmp eq i64 %i, %n
  br i1 %done, label %finish, label %check
check:
  %omit = icmp eq i64 %i, %skip
  br i1 %omit, label %write, label %copy
copy:
  %addr = getelementptr {repr}, ptr %source, i64 %i
  %value = load {repr}, ptr %addr, align 1
{retain}  br label %write
write:
  %element = phi {repr} [ zeroinitializer, %check ], [ %value, %copy ]
  %dest = getelementptr {repr}, ptr %target, i64 %i
  store {repr} %element, ptr %dest, align 1
  %next = add i64 %i, 1
  br label %test
finish:"#
        ))
    }

    pub(super) fn append(&mut self, t: &Ty, at: usize) -> Result<String> {
        let name = format!("array.append.{}", self.memory_id(t));
        if !self.symbols.insert(name.clone()) {
            return Ok(name);
        }
        let edit = self.editable(t, at)?;
        let item = array::element(t, at)?;
        let repr = layout::ty(self.world, item, at)?;
        let (_, push) = self.builder(t, at)?;
        writeln!(
            self.output,
            r#"define internal ptr @{name}(ptr %xs, {repr} %item) {{
  %slot = alloca %builder
  %cell = call ptr @{edit}(ptr %xs, i64 -1)
  %capacity = getelementptr %header, ptr %cell, i32 0, i32 1
  %cap = load i64, ptr %capacity
  %limit = getelementptr %builder, ptr %slot, i32 0, i32 1
  store i64 %cap, ptr %limit
  store ptr %cell, ptr %slot
  call {{}} @{push}(ptr %slot, {repr} %item)
  %result = load ptr, ptr %slot
  ret ptr %result
}}"#
        )
        .unwrap();
        Ok(name)
    }

    pub(super) fn replace(&mut self, t: &Ty, checked: Option<&Ty>, at: usize) -> Result<String> {
        let mode = if checked.is_some() {
            "checked"
        } else {
            "internal"
        };
        let name = format!("array.replace.{mode}.{}", self.memory_id(t));
        if !self.symbols.insert(name.clone()) {
            return Ok(name);
        }
        let edit = self.editable(t, at)?;
        let item = array::element(t, at)?;
        let repr = layout::ty(self.world, item, at)?;
        let mut release = String::new();
        self.reference(&mut release, item, "%old", false, at)?;
        let (result, failure, success) = if let Some(option) = checked {
            let result = layout::ty(self.world, option, at)?;
            let missing = layout::tag_index(self.world, option, "None", at)?;
            let tag = layout::tag_index(self.world, option, "Some", at)?;
            let field = tag + 1;
            let mut failure = String::new();
            self.reference(&mut failure, t, "%xs", false, at)?;
            self.reference(&mut failure, item, "%item", false, at)?;
            write!(failure, "  %none = insertvalue {result} zeroinitializer, i32 {missing}, 0\n  ret {result} %none").unwrap();
            let success = format!(
                "  %tagged = insertvalue {result} zeroinitializer, i32 {tag}, 0\n  %some = insertvalue {result} %tagged, ptr %cell, {field}, 0\n  ret {result} %some"
            );
            (result, failure, success)
        } else {
            // Graph operations have already established the slot invariant.
            (
                "ptr".into(),
                "  call void @host.abort()\n  unreachable".into(),
                "  ret ptr %cell".into(),
            )
        };
        writeln!(
            self.output,
            r#"define internal {result} @{name}(ptr %xs, i64 %index, {repr} %item) {{
  %len = getelementptr %header, ptr %xs, i64 1
  %n = load i64, ptr %len, align 1
  %valid = icmp ult i64 %index, %n
  br i1 %valid, label %replace, label %fail
fail:
{failure}
replace:
  %cell = call ptr @{edit}(ptr %xs, i64 %index)
  %size = getelementptr %header, ptr %cell, i64 1
  %data = getelementptr i64, ptr %size, i64 1
  %addr = getelementptr {repr}, ptr %data, i64 %index
  %old = load {repr}, ptr %addr, align 1
  store {repr} %item, ptr %addr, align 1
{release}{success}
}}"#
        )
        .unwrap();
        Ok(name)
    }
}
