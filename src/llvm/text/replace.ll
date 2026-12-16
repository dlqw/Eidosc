declare i64 @eidos_rt_replace_length(ptr, i64, ptr, i64, ptr, i64)
declare void @eidos_rt_replace_copy(ptr, i64, ptr, i64, ptr, i64, ptr)

define internal ptr @Text.replace(ptr %pattern, ptr %replacement, ptr %s) {
entry:
  %p = call ptr @text.data(ptr %pattern)
  %size = call i64 @text.length(ptr %pattern)
  %r = call ptr @text.data(ptr %replacement)
  %width = call i64 @text.length(ptr %replacement)
  %data = call ptr @text.data(ptr %s)
  %len = call i64 @text.length(ptr %s)
  %n = call i64 @eidos_rt_replace_length(ptr %data, i64 %len, ptr %p, i64 %size, ptr %r, i64 %width)
  switch i64 %n, label %copy [i64 -1, label %keep i64 -2, label %fail]
keep:
  call void @rc.dup(ptr %s)
  ret ptr %s
fail:
  call void @host.abort()
  unreachable
copy:
  %result = call ptr @text.allocate(i64 %n)
  %dest = call ptr @text.data(ptr %result)
  call void @eidos_rt_replace_copy(ptr %data, i64 %len, ptr %p, i64 %size, ptr %r, i64 %width, ptr %dest)
  ret ptr %result
}
