//! Index borrowed payload addresses in logical order, then queue element
//! comparisons on the enclosing iterative walk. The temporary index never
//! owns a value and is released before any child comparison can fail.
use super::*;

impl Backend<'_> {
    pub(super) fn container_step(
        &mut self,
        out: &mut String,
        key: &str,
        t: &Ty,
        at: usize,
    ) -> Result<()> {
        let queue = t.root() == "Queue.Queue";
        let node = if queue {
            layout::variants(self.world, t, at)?[0].1[0].clone()
        } else {
            t.clone()
        };
        let tag = layout::tag_index(
            self.world,
            &node,
            if queue { "Cons" } else { "Dict.Node" },
            at,
        )?;
        let payload = tag + 1;
        if !self.has_payload(&node, tag) {
            out.push_str("  ret i1 true\n");
            return Ok(());
        }
        let repr = layout::ty(self.world, &memory::payload(self.world, &node, at)?, at)?;
        let root = layout::ty(self.world, t, at)?;
        if queue {
            // The front is stored forwards and the back in reverse order.
            writeln!(
                self.output,
                r#"define internal void @{key}.fill(ptr %list, ptr %start, i64 %stride) {{
entry:
  br label %test
test:
  %node = phi ptr [ %list, %entry ], [ %tail, %cons ]
  %slot = phi ptr [ %start, %entry ], [ %next, %cons ]
  %data = getelementptr %header, ptr %node, i64 1
  %tag = load i32, ptr %data, align 1
  %nil = icmp ne i32 %tag, {tag}
  br i1 %nil, label %done, label %cons
cons:
  store ptr %data, ptr %slot
  %rest = getelementptr {repr}, ptr %data, i32 0, i32 {payload}, i32 1
  %tail = load ptr, ptr %rest, align 1
  %next = getelementptr ptr, ptr %slot, i64 %stride
  br label %test
done:
  ret void
}}"#
            )
            .unwrap();
        } else {
            // Recursion is bounded by the height of the private AVL tree.
            writeln!(
                self.output,
                r#"define internal ptr @{key}.fill(ptr %node, ptr %start) {{
  %data = getelementptr %header, ptr %node, i64 1
  %tag = load i32, ptr %data, align 1
  %empty = icmp eq i32 %tag, 0
  br i1 %empty, label %done, label %visit
done:
  ret ptr %start
visit:
  %lp = getelementptr {repr}, ptr %data, i32 0, i32 {payload}, i32 2
  %rp = getelementptr {repr}, ptr %data, i32 0, i32 {payload}, i32 3
  %left = load ptr, ptr %lp, align 1
  %right = load ptr, ptr %rp, align 1
  %slot = call ptr @{key}.fill(ptr %left, ptr %start)
  store ptr %data, ptr %slot
  %next = getelementptr ptr, ptr %slot, i64 1
  %end = tail call ptr @{key}.fill(ptr %right, ptr %next)
  ret ptr %end
}}"#
            )
            .unwrap();
        }
        for s in ["a", "b"] {
            if queue {
                writeln!(
                    out,
                    "  %{s}.size = getelementptr {root}, ptr %{s}, i32 0, i32 1, i32 2"
                )
                .unwrap();
            } else {
                writeln!(
                    out,
                    r#"  %{s}.root = load ptr, ptr %{s}, align 1
  %{s}.data = getelementptr %header, ptr %{s}.root, i64 1
  %{s}.tag = load i32, ptr %{s}.data, align 1
  %{s}.size = getelementptr {repr}, ptr %{s}.data, i32 0, i32 {payload}, i32 5"#
                )
                .unwrap();
            }
        }
        if !queue {
            out.push_str(
                r#"  %both = or i32 %a.tag, %b.tag
  %empty = icmp eq i32 %both, 0
  br i1 %empty, label %done, label %check
check:
  %same = icmp eq i32 %a.tag, %b.tag
  br i1 %same, label %sizes, label %different
sizes:
"#,
            );
        }
        out.push_str(
            r#"  %n = load i64, ptr %a.size, align 1
  %m = load i64, ptr %b.size, align 1
  %equal = icmp eq i64 %n, %m
  br i1 %equal, label %test, label %different
different:
  ret i1 false
test:
  %zero = icmp eq i64 %n, 0
  br i1 %zero, label %done, label %allocate
allocate:
  %bytes = call i64 @array.size(i64 %n, i64 16)
  %a.items = call ptr @host.allocate(i64 %bytes)
  %oom = icmp eq ptr %a.items, null
  br i1 %oom, label %fail, label %fill
fail:
  call void @host.abort()
  unreachable
fill:
  %b.items = getelementptr ptr, ptr %a.items, i64 %n
  %last = sub i64 %n, 1
"#,
        );
        for s in ["a", "b"] {
            if queue {
                writeln!(
                    out,
                    r#"  %{s}.fp = getelementptr {root}, ptr %{s}, i32 0, i32 1, i32 0
  %{s}.bp = getelementptr {root}, ptr %{s}, i32 0, i32 1, i32 1
  %{s}.front = load ptr, ptr %{s}.fp, align 1
  %{s}.back = load ptr, ptr %{s}.bp, align 1
  %{s}.end = getelementptr ptr, ptr %{s}.items, i64 %last
  call void @{key}.fill(ptr %{s}.front, ptr %{s}.items, i64 1)
  call void @{key}.fill(ptr %{s}.back, ptr %{s}.end, i64 -1)"#
                )
                .unwrap();
            } else {
                writeln!(out, "  call ptr @{key}.fill(ptr %{s}.root, ptr %{s}.items)").unwrap();
            }
        }
        out.push_str(
            r#"  br label %push
push:
  %remaining = phi i64 [ %n, %fill ], [ %i, %push ]
  %i = sub i64 %remaining, 1
  %left = getelementptr ptr, ptr %a.items, i64 %i
  %right = getelementptr ptr, ptr %b.items, i64 %i
  %x = load ptr, ptr %left
  %y = load ptr, ptr %right
"#,
        );
        for (i, field) in t.parts().1.iter().enumerate().rev() {
            let step = self.eq_step(field, at)?;
            writeln!(
                out,
                r#"  %x{i} = getelementptr {repr}, ptr %x, i32 0, i32 {payload}, i32 {i}
  %y{i} = getelementptr {repr}, ptr %y, i32 0, i32 {payload}, i32 {i}
  call void @work.push(ptr %work, ptr @{step}, ptr %x{i}, ptr %y{i}, i64 0)"#
            )
            .unwrap();
        }
        out.push_str(
            r#"  %first = icmp eq i64 %i, 0
  br i1 %first, label %release, label %push
release:
  call void @host.free(ptr %a.items)
  br label %done
done:
  ret i1 true
"#,
        );
        Ok(())
    }
}
