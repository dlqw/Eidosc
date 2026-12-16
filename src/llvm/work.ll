; Actions only borrow fields of live roots. The initial page lives in the
; caller's frame. Reading a task must precede the next push or pop.
%work.task = type {ptr, ptr, ptr, i64}
%work.page = type {ptr, i64, [64 x %work.task]}

define internal void @work.push(ptr %work, ptr %action, ptr %address, ptr %other, i64 %index) {
append:
  %page = load ptr, ptr %work
  %count = getelementptr %work.page, ptr %page, i32 0, i32 1
  %n = load i64, ptr %count
  %full = icmp eq i64 %n, 64
  br i1 %full, label %grow, label %store
grow:
  %next = call ptr @host.allocate(i64 ptrtoint (ptr getelementptr (%work.page, ptr null, i64 1) to i64))
  %oom = icmp eq ptr %next, null
  br i1 %oom, label %fail, label %link
fail:
  call void @host.abort()
  unreachable
link:
  store ptr %page, ptr %next
  store ptr %next, ptr %work
  br label %store
store:
  %p = phi ptr [ %page, %append ], [ %next, %link ]
  %i = phi i64 [ %n, %append ], [ 0, %link ]
  %slot = getelementptr %work.page, ptr %p, i32 0, i32 2, i64 %i
  %a = insertvalue %work.task poison, ptr %action, 0
  %b = insertvalue %work.task %a, ptr %address, 1
  %c = insertvalue %work.task %b, ptr %other, 2
  %task = insertvalue %work.task %c, i64 %index, 3
  store %work.task %task, ptr %slot
  %size = add i64 %i, 1
  %length = getelementptr %work.page, ptr %p, i32 0, i32 1
  store i64 %size, ptr %length
  ret void
}

define internal ptr @work.take(ptr %work) {
  br label %test

test:
  %page = load ptr, ptr %work
  %length = getelementptr %work.page, ptr %page, i32 0, i32 1
  %n = load i64, ptr %length
  %empty = icmp eq i64 %n, 0
  br i1 %empty, label %unlink, label %pop
unlink:
  %previous = load ptr, ptr %page
  %done = icmp eq ptr %previous, null
  br i1 %done, label %exit, label %release
release:
  store ptr %previous, ptr %work
  call void @host.free(ptr %page)
  br label %test
pop:
  %last = sub i64 %n, 1
  store i64 %last, ptr %length
  %slot = getelementptr %work.page, ptr %page, i32 0, i32 2, i64 %last
  ret ptr %slot
exit:
  ret ptr null
}
