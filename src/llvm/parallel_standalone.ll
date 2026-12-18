declare i32 @eidos_cpu_count()
declare ptr @eidos_launch(ptr, ptr)
declare void @eidos_join(ptr)
define internal i32 @parallel.cpus() {
  %count = call i32 @eidos_cpu_count()
  ret i32 %count
}
define internal ptr @parallel.launch(ptr %worker, ptr %ctx) {
  %thread = call ptr @eidos_launch(ptr %worker, ptr %ctx)
  ret ptr %thread
}
define internal void @parallel.wait(ptr %thread) {
  call void @eidos_join(ptr %thread)
  ret void
}
