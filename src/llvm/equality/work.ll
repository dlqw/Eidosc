; On the first mismatch, discard the remaining pages without visiting
; siblings. No borrowed field needs a release.
define internal i1 @eq.run(ptr %action, ptr %a, ptr %b) {
entry:
  %work = alloca ptr
  %first = alloca %work.page
  %count = getelementptr %work.page, ptr %first, i32 0, i32 1
  store ptr null, ptr %first
  store i64 0, ptr %count
  store ptr %first, ptr %work
  br label %invoke
invoke:
  %fn = phi ptr [ %action, %entry ], [ %next, %pop ]
  %left = phi ptr [ %a, %entry ], [ %x, %pop ]
  %right = phi ptr [ %b, %entry ], [ %y, %pop ]
  %i = phi i64 [ 0, %entry ], [ %index, %pop ]
  %same = call i1 %fn(ptr %work, ptr %left, ptr %right, i64 %i)
  br i1 %same, label %test, label %clear
test:
  %slot = call ptr @work.take(ptr %work)
  %done = icmp eq ptr %slot, null
  br i1 %done, label %equal, label %pop
pop:
  %task = load %work.task, ptr %slot
  %next = extractvalue %work.task %task, 0
  %x = extractvalue %work.task %task, 1
  %y = extractvalue %work.task %task, 2
  %index = extractvalue %work.task %task, 3
  br label %invoke
equal:
  ret i1 true
clear:
  %page = load ptr, ptr %work
  %base = icmp eq ptr %page, %first
  br i1 %base, label %different, label %release
release:
  %prev = load ptr, ptr %page
  store ptr %prev, ptr %work
  call void @host.free(ptr %page)
  br label %clear
different:
  ret i1 false
}
