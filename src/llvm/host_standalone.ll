declare void @eidos_host_abort() noreturn
declare noalias ptr @eidos_host_alloc(i64)
declare void @eidos_host_free(ptr)
declare ptr @eidos_host_realloc(ptr, i64)
declare i32 @eidos_host_putchar(i32)

define internal void @host.abort() alwaysinline noreturn {
  call void @eidos_host_abort()
  unreachable
}
define internal ptr @host.allocate(i64 %size) alwaysinline {
  %p = call ptr @eidos_host_alloc(i64 %size)
  ret ptr %p
}
define internal void @host.free(ptr %p) alwaysinline {
  call void @eidos_host_free(ptr %p)
  ret void
}
define internal ptr @host.resize(ptr %old, i64 %size) alwaysinline {
  %new = call ptr @eidos_host_realloc(ptr %old, i64 %size)
  ret ptr %new
}
define internal i32 @host.putchar(i32 %byte) alwaysinline {
  %status = call i32 @eidos_host_putchar(i32 %byte)
  ret i32 %status
}
