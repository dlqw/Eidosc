; A live array keeps capacity in the work-list word. Its last release
; overwrites this word with the next link before the destructor runs.

define internal i64 @array.size(i64 %n, i64 %stride) {
  %pair = call { i64, i1 } @llvm.umul.with.overflow.i64(i64 %n, i64 %stride)
  %bytes = extractvalue { i64, i1 } %pair, 0
  %overflow = extractvalue { i64, i1 } %pair, 1
  %prefix = ptrtoint ptr getelementptr ({ %header, i64 }, ptr null, i64 1) to i64
  %total = add i64 %bytes, %prefix
  %wrapped = icmp ult i64 %total, %bytes
  %bad = or i1 %wrapped, %overflow
  br i1 %bad, label %fail, label %ok
fail:
  call void @host.abort()
  unreachable
ok:
  ret i64 %total
}

define internal void @rc.dup(ptr %p) {
  %empty = icmp eq ptr %p, null
  br i1 %empty, label %done, label %increment
increment:
  %old = call i64 @rc.count(ptr %p)
  %static = icmp eq i64 %old, -1
  br i1 %static, label %done, label %dynamic
dynamic:
  call void @rc.increment(ptr %p, i64 %old)
  br label %done
done:
  ret void
}

define internal ptr @rc.release(ptr %p, ptr %work) {
  %empty = icmp eq ptr %p, null
  br i1 %empty, label %skip, label %decrement
decrement:
  %old = call i64 @rc.count(ptr %p)
  %static = icmp eq i64 %old, -1
  br i1 %static, label %skip, label %dynamic
dynamic:
  %last = call i1 @rc.decrement(ptr %p, i64 %old)
  br i1 %last, label %push, label %skip
push:
  %link = getelementptr %header, ptr %p, i32 0, i32 1
  store ptr %work, ptr %link
  ret ptr %p
skip:
  ret ptr %work
}

define internal void @rc.drain(ptr %first) {
entry:
  br label %next
next:
  %cell = phi ptr [ %first, %entry ], [ %rest, %pop ]
  %empty = icmp eq ptr %cell, null
  br i1 %empty, label %done, label %pop
pop:
  %link = getelementptr %header, ptr %cell, i32 0, i32 1
  %work = load ptr, ptr %link
  %slot = getelementptr %header, ptr %cell, i32 0, i32 2
  %destroy = load ptr, ptr %slot
  %rest = call ptr %destroy(ptr %cell, ptr %work, ptr @rc.release)
  call void @host.free(ptr %cell)
  br label %next
done:
  ret void
}

; When the array started unique the loop moved every element out. Shared
; arrays retained each element and must still release the full container.
define internal void @array.consumed(ptr %xs, i1 %moved) {
  br i1 %moved, label %empty, label %shared
empty:
  call void @host.free(ptr %xs)
  ret void
shared:
  %work = call ptr @rc.release(ptr %xs, ptr null)
  call void @rc.drain(ptr %work)
  ret void
}

; The type of a candidate is known statically, but its active variant
; can be smaller than the new payload. Private nodes keep the actual
; capacity in the work-list word. Never read it after publication.
define internal ptr @rc.allocate(ptr %candidate, i64 %size, ptr %destroy) {
  %empty = icmp eq ptr %candidate, null
  br i1 %empty, label %allocate, label %check
check:
  %count = call i64 @rc.count(ptr %candidate)
  %unique = icmp eq i64 %count, 1
  br i1 %unique, label %space, label %shared
space:
  %bytes = getelementptr %header, ptr %candidate, i32 0, i32 1
  %available = load i64, ptr %bytes
  %fits = icmp uge i64 %available, %size
  br i1 %fits, label %reuse, label %shared
reuse:
  ; The old and new constructors can own different edges.
  %oldslot = getelementptr %header, ptr %candidate, i32 0, i32 2
  %previous = load ptr, ptr %oldslot
  %pending = call ptr %previous(ptr %candidate, ptr null, ptr @rc.release)
  call void @rc.drain(ptr %pending)
  store ptr %destroy, ptr %oldslot
  ret ptr %candidate
shared:
  %dead = call ptr @rc.release(ptr %candidate, ptr null)
  call void @rc.drain(ptr %dead)
  br label %allocate
allocate:
  %p = call ptr @host.allocate(i64 %size)
  %oom = icmp eq ptr %p, null
  br i1 %oom, label %fail, label %init
fail:
  call void @host.abort()
  unreachable
init:
  store i64 1, ptr %p
  %capacity = getelementptr %header, ptr %p, i32 0, i32 1
  store i64 %size, ptr %capacity
  %slot = getelementptr %header, ptr %p, i32 0, i32 2
  store ptr %destroy, ptr %slot
  ret ptr %p
}
