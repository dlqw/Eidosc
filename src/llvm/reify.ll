; Until initialization each fresh cell carries the borrowed source,
; the next pending cell and a function that installs the real header.
define internal void @instance.finish(ptr %work) {
entry:
  br label %test
test:
  %p = load ptr, ptr %work
  %done = icmp eq ptr %p, null
  br i1 %done, label %exit, label %fill
fill:
  %source = load ptr, ptr %p
  %link = getelementptr %header, ptr %p, i32 0, i32 1
  %next = load ptr, ptr %link
  store ptr %next, ptr %work
  %slot = getelementptr %header, ptr %p, i32 0, i32 2
  %init = load ptr, ptr %slot
  call void %init(ptr %p, ptr %source, ptr %work)
  br label %test
exit:
  ret void
}
