//! Forward construction for the standard List instances. A unique cell
//! transfers both fields to the loop. After the first shared cell the loop
//! borrows the entire suffix, keeping just its original root alive.
use super::*;

impl Backend<'_> {
    pub(in crate::llvm) fn list_map(
        &mut self,
        sig: &Ty,
        at: usize,
        callback: Option<&callback::Callback>,
        borrowed: &Set<usize>,
    ) -> Result<String> {
        let dynamic = callback::Callback::indirect();
        let cb = callback.unwrap_or(&dynamic);
        let (args, out) = sig.split(2);
        let source = &args[1];
        let input = source.parts().1[0];
        let output = out.parts().1[0];
        let a = layout::ty(self.world, input, at)?;
        let z = layout::ty(self.world, output, at)?;
        let suffix = cb.check(self, &[&a], &z, at)?;
        let borrow_list = borrowed.contains(&1);
        let borrow_fn = borrowed.contains(&0);
        let key = format!(
            "list.map.{}.{}{}{suffix}",
            self.memory_id(sig),
            u8::from(borrow_list),
            u8::from(borrow_fn)
        );
        if !self.symbols.insert(key.clone()) {
            return Ok(key);
        }
        self.ensure_rc();
        let list = layout::payload(self.world, source, at)?;
        let result = layout::payload(self.world, &out, at)?;
        let cons = layout::tag_index(self.world, &out, "Cons", at)?;
        let nil = layout::tag_index(self.world, &out, "Nil", at)?;
        let empty = self.static_variant(&out, nil, at)?;
        let destroy = self.destructor(&out, Some(cons), at)?;
        let tag = cons + 1;
        let Item { before, after } = Item::transfer(self, input, cb.borrows_item, at)?;
        let callback::Callback {
            repr,
            setup,
            retain,
            prefix,
            ..
        } = cb;
        let release = if borrow_fn { "" } else { &cb.release };
        let close = if borrow_list {
            ""
        } else {
            "  %dead = call ptr @rc.release(ptr %held, ptr null)\n  call void @rc.drain(ptr %dead)\n"
        };
        let root = if borrow_list { "%source" } else { "null" };
        // In the non-reuse case a unique old cell has no remaining edges:
        // the callback took its item and the next iteration owns its tail.
        let allocate = if source == &out && self.module.reuse_nodes {
            format!(
                r#"  br i1 %unique, label %publish, label %fresh
fresh:
  %new = call ptr @rc.allocate(ptr null, i64 %size, ptr @{destroy})
  br label %publish
publish:
  %dest = phi ptr [ %cell, %produce ], [ %new, %fresh ]"#
            )
        } else {
            format!(
                r#"  br i1 %unique, label %discard, label %publish
discard:
  call void @host.free(ptr %cell)
  br label %publish
publish:
  %dest = call ptr @rc.allocate(ptr null, i64 %size, ptr @{destroy})"#
            )
        };
        writeln!(
            self.output,
            r#"define internal ptr @{key}({repr} %f, ptr %source) {{
entry:
{setup}  %head = alloca ptr
  %size = ptrtoint ptr getelementptr ({{%header, {result}}}, ptr null, i64 1) to i64
  br label %loop
loop:
  %cell = phi ptr [ %source, %entry ], [ %tail, %publish ]
  %slot = phi ptr [ %head, %entry ], [ %link, %publish ]
  %held = phi ptr [ {root}, %entry ], [ %owner, %publish ]
  %addr = getelementptr %header, ptr %cell, i64 1
  %kind = load i32, ptr %addr, align 1
  %empty = icmp eq i32 %kind, {nil}
  br i1 %empty, label %done, label %ownership
ownership:
  %owned = icmp eq ptr %held, null
  br i1 %owned, label %inspect, label %read
inspect:
  %refs = call i64 @rc.count(ptr %cell)
  %single = icmp eq i64 %refs, 1
  %saved = select i1 %single, ptr null, ptr %cell
  br label %read
read:
  %owner = phi ptr [ %held, %ownership ], [ %saved, %inspect ]
  %unique = icmp eq ptr %owner, null
  %item = getelementptr {list}, ptr %addr, i32 0, i32 {tag}, i32 0
  %value = load {a}, ptr %item, align 1
  %next = getelementptr {list}, ptr %addr, i32 0, i32 {tag}, i32 1
  %tail = load ptr, ptr %next, align 1
{before}{retain}  %mapped = call {z} {prefix}{a} %value)
{after}  br label %produce
produce:
{allocate}
  %target = getelementptr %header, ptr %dest, i64 1
  %tagged = insertvalue {result} zeroinitializer, i32 {cons}, 0
  %filled = insertvalue {result} %tagged, {z} %mapped, {tag}, 0
  store {result} %filled, ptr %target, align 1
  store ptr %dest, ptr %slot, align 1
  %link = getelementptr {result}, ptr %target, i32 0, i32 {tag}, i32 1
  br label %loop
done:
  store ptr @{empty}, ptr %slot, align 1
  %result = load ptr, ptr %head
{close}{release}  ret ptr %result
}}"#
        )
        .unwrap();
        Ok(key)
    }

    pub(in crate::llvm) fn list_fold(
        &mut self,
        sig: &Ty,
        at: usize,
        callback: Option<&callback::Callback>,
        borrowed: &Set<usize>,
    ) -> Result<String> {
        let dynamic = callback::Callback::indirect();
        let cb = callback.unwrap_or(&dynamic);
        let (args, out) = sig.split(3);
        let source = &args[2];
        let a = layout::ty(self.world, source.parts().1[0], at)?;
        let z = layout::ty(self.world, &out, at)?;
        let suffix = cb.check(self, &[&z, &a], &z, at)?;
        let borrow_list = borrowed.contains(&2);
        let borrow_fn = borrowed.contains(&0);
        let key = format!(
            "list.fold.{}.{}{}{suffix}",
            self.memory_id(sig),
            u8::from(borrow_list),
            u8::from(borrow_fn)
        );
        if !self.symbols.insert(key.clone()) {
            return Ok(key);
        }
        self.ensure_rc();
        let list = layout::payload(self.world, source, at)?;
        let tag = layout::tag_index(self.world, source, "Cons", at)? + 1;
        let nil = layout::tag_index(self.world, source, "Nil", at)?;
        let callback::Callback {
            repr,
            setup,
            retain,
            ..
        } = cb;
        let release = if borrow_fn { "" } else { &cb.release };
        // Scalar heads carry no edges. Free an exclusive prefix as we go
        // and preserve just one owner for the first shared suffix.
        let (owner, advance, close) = if borrow_list {
            ("", "", "")
        } else {
            (
                "  %held = phi ptr [ null, %entry ], [ %owner, %advance ]\n",
                r#"  %owned = icmp eq ptr %held, null
  br i1 %owned, label %inspect, label %advance
inspect:
  %refs = call i64 @rc.count(ptr %cell)
  %unique = icmp eq i64 %refs, 1
  br i1 %unique, label %free, label %advance
free:
  call void @host.free(ptr %cell)
  br label %advance
advance:
  %owner = phi ptr [ %held, %read ], [ %cell, %inspect ], [ null, %free ]
"#,
                "  %dead = call ptr @rc.release(ptr %held, ptr null)\n  call void @rc.drain(ptr %dead)\n",
            )
        };
        let back = if borrow_list { "read" } else { "advance" };
        let step = cb.fold_step(&z, &a);
        writeln!(
            self.output,
            r#"define internal {z} @{key}({repr} %f, {z} %init, ptr %source) {{
entry:
{setup}  br label %loop
loop:
{owner}  %cell = phi ptr [ %source, %entry ], [ %tail, %{back} ]
  %acc = phi {z} [ %init, %entry ], [ %result, %{back} ]
  %addr = getelementptr %header, ptr %cell, i64 1
  %kind = load i32, ptr %addr, align 1
  %empty = icmp eq i32 %kind, {nil}
  br i1 %empty, label %done, label %read
read:
  %item = getelementptr {list}, ptr %addr, i32 0, i32 {tag}, i32 0
  %value = load {a}, ptr %item, align 1
  %next = getelementptr {list}, ptr %addr, i32 0, i32 {tag}, i32 1
  %tail = load ptr, ptr %next, align 1
{retain}{step}
{advance}  br label %loop
done:
{close}{release}  ret {z} %acc
}}"#
        )
        .unwrap();
        Ok(key)
    }
}
