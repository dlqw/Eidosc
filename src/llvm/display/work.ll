; Every task borrows a field of the root until display.run returns.
; A null action represents a run of closing parentheses. Adjacent runs
; merge, so a list spine needs only the initial stack page.
define internal void @display.push(ptr %work, ptr %action, ptr %address, i64 %index) {
entry:
  %page = load ptr, ptr %work
  %count = getelementptr %work.page, ptr %page, i32 0, i32 1
  %n = load i64, ptr %count
  %close = icmp eq ptr %action, null
  %nonempty = icmp ne i64 %n, 0
  %check = and i1 %close, %nonempty
  br i1 %check, label %peek, label %append
peek:
  %last = sub i64 %n, 1
  %top = getelementptr %work.page, ptr %page, i32 0, i32 2, i64 %last
  %previous = load ptr, ptr %top
  %same = icmp eq ptr %previous, null
  br i1 %same, label %merge, label %append
merge:
  %reps = getelementptr %work.task, ptr %top, i32 0, i32 3
  %old = load i64, ptr %reps
  %more = add i64 %old, %index
  store i64 %more, ptr %reps
  ret void
append:
  call void @work.push(ptr %work, ptr %action, ptr %address, ptr null, i64 %index)
  ret void
}

define internal void @display.comma(ptr %sink, ptr %work, ptr %address, i64 %index) {
  call void @write.byte(ptr %sink, i32 44)
  call void @write.byte(ptr %sink, i32 32)
  ret void
}

define internal void @display.run(ptr %sink, ptr %action, ptr %root) {
entry:
  %work = alloca ptr
  %first = alloca %work.page
  %count = getelementptr %work.page, ptr %first, i32 0, i32 1
  store ptr null, ptr %first
  store i64 0, ptr %count
  store ptr %first, ptr %work
  call void %action(ptr %sink, ptr %work, ptr %root, i64 0)
  br label %test
test:
  %slot = call ptr @work.take(ptr %work)
  %done = icmp eq ptr %slot, null
  br i1 %done, label %exit, label %pop
pop:
  %task = load %work.task, ptr %slot
  %fn = extractvalue %work.task %task, 0
  %address = extractvalue %work.task %task, 1
  %index = extractvalue %work.task %task, 3
  %close = icmp eq ptr %fn, null
  br i1 %close, label %repeat, label %invoke
repeat:
  %remaining = phi i64 [ %index, %pop ], [ %left, %repeat ]
  call void @write.byte(ptr %sink, i32 41)
  %left = sub i64 %remaining, 1
  %end = icmp eq i64 %left, 0
  br i1 %end, label %test, label %repeat
invoke:
  call void %fn(ptr %sink, ptr %work, ptr %address, i64 %index)
  br label %test
exit:
  ret void
}
