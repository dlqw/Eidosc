; Never wait for another scope to return a worker permit: both branches
; can themselves contain joins, and blocking for a permit could deadlock.
@parallel.active = internal global i32 0, align 4
@parallel.limit = internal global i32 0, align 4

define internal i32 @parallel.capacity() {
  %cached = load atomic i32, ptr @parallel.limit monotonic, align 4
  %unknown = icmp eq i32 %cached, 0
  br i1 %unknown, label %query, label %ready
ready:
  ret i32 %cached
query:
  %count = call i32 @parallel.cpus()
  %valid = icmp sgt i32 %count, 0
  %limit = select i1 %valid, i32 %count, i32 1
  store atomic i32 %limit, ptr @parallel.limit monotonic, align 4
  ret i32 %limit
}

define internal void @parallel.release() {
  %old = atomicrmw sub ptr @parallel.active, i32 1 monotonic
  ret void
}

define internal ptr @parallel.start(ptr %worker, ptr %ctx, ptr %root) {
entry:
  %limit = call i32 @parallel.capacity()
  %initial = load atomic i32, ptr @parallel.active monotonic, align 4
  br label %test
test:
  %running = phi i32 [ %initial, %entry ], [ %prior, %reserve ]
  %available = icmp ult i32 %running, %limit
  br i1 %available, label %reserve, label %local
reserve:
  ; Only successful reservations count. Contending callers that fall
  ; back to local execution must never transiently exceed the limit.
  %next = add i32 %running, 1
  %pair = cmpxchg ptr @parallel.active, i32 %running, i32 %next monotonic monotonic
  %prior = extractvalue {i32, i1} %pair, 0
  %reserved = extractvalue {i32, i1} %pair, 1
  br i1 %reserved, label %start, label %test
start:
  call void @rc.publish(ptr %root)
  %thread = call ptr @parallel.launch(ptr %worker, ptr %ctx)
  %ok = icmp ne ptr %thread, null
  br i1 %ok, label %done, label %failed
done:
  ret ptr %thread
failed:
  call void @parallel.release()
  br label %local
local:
  ret ptr null
}
