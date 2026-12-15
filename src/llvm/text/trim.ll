declare ptr @eidos_rt_trim(ptr, i64, ptr)

define internal ptr @Text.trim(ptr %s) {
  %size = alloca i64
  %data = call ptr @text.data(ptr %s)
  %n = call i64 @text.length(ptr %s)
  %src = call ptr @eidos_rt_trim(ptr %data, i64 %n, ptr %size)
  %len = load i64, ptr %size
  %all = icmp eq i64 %n, %len
  br i1 %all, label %keep, label %copy
keep:
  call void @rc.dup(ptr %s)
  ret ptr %s
copy:
  %part = call ptr @text.copy(ptr %src, i64 %len)
  ret ptr %part
}
