; Positive counts are confined to one thread. Published objects set the
; sign bit permanently. -1 is reserved for immutable static storage.
define internal i64 @rc.count(ptr %p) alwaysinline {
  %n = load atomic i64, ptr %p monotonic, align 8
  ret i64 %n
}

define internal void @rc.increment(ptr %p, i64 %old) alwaysinline {
  %local = icmp sgt i64 %old, 0
  br i1 %local, label %private, label %shared
private:
  %new = add i64 %old, 1
  %bad = icmp eq i64 %new, 9223372036854775807
  br i1 %bad, label %fail, label %save
save:
  store i64 %new, ptr %p
  ret void
shared:
  %prior = atomicrmw add ptr %p, i64 1 monotonic, align 8
  %overflow = icmp uge i64 %prior, -2
  br i1 %overflow, label %fail, label %done
fail:
  call void @host.abort()
  unreachable
done:
  ret void
}

define internal i1 @rc.decrement(ptr %p, i64 %old) alwaysinline {
  %local = icmp sgt i64 %old, 0
  br i1 %local, label %private, label %shared
private:
  %new = sub i64 %old, 1
  store i64 %new, ptr %p
  %last = icmp eq i64 %new, 0
  ret i1 %last
shared:
  %prior = atomicrmw sub ptr %p, i64 1 acq_rel, align 8
  %final = icmp eq i64 %prior, -9223372036854775807
  ret i1 %final
}

; Only the owner of an unpublished graph may mark it. A negative count
; means this entire subgraph is already shared, or queued by this walk.
define internal ptr @rc.mark(ptr %p, ptr %pending) {
  %empty = icmp eq ptr %p, null
  br i1 %empty, label %skip, label %check
check:
  %count = call i64 @rc.count(ptr %p)
  %local = icmp sgt i64 %count, 0
  br i1 %local, label %push, label %skip
push:
  %tagged = or i64 %count, -9223372036854775808
  store atomic i64 %tagged, ptr %p monotonic, align 8
  %link = getelementptr %header, ptr %p, i32 0, i32 1
  store ptr %pending, ptr %link
  ret ptr %p
skip:
  ret ptr %pending
}

; Thread creation synchronizes the completed walk with the worker.
; Published arrays no longer use their capacity word for mutation.
define internal void @rc.publish(ptr %root) {
entry:
  %first = call ptr @rc.mark(ptr %root, ptr null)
  br label %next
next:
  %cell = phi ptr [ %first, %entry ], [ %rest, %pop ]
  %empty = icmp eq ptr %cell, null
  br i1 %empty, label %done, label %pop
pop:
  %link = getelementptr %header, ptr %cell, i32 0, i32 1
  %work = load ptr, ptr %link
  store ptr null, ptr %link
  %slot = getelementptr %header, ptr %cell, i32 0, i32 2
  %trace = load ptr, ptr %slot
  %rest = call ptr %trace(ptr %cell, ptr %work, ptr @rc.mark)
  br label %next
done:
  ret void
}
