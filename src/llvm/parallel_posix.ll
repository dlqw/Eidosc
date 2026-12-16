; The supported 64-bit pthread ABIs use a pointer-sized thread identifier.
declare i32 @pthread_create(ptr, ptr, ptr, ptr)
declare i32 @pthread_join(ptr, ptr)

define internal ptr @parallel.launch(ptr %worker, ptr %ctx) {
  %slot = alloca ptr
  %status = call i32 @pthread_create(ptr %slot, ptr null, ptr %worker, ptr %ctx)
  %ok = icmp eq i32 %status, 0
  br i1 %ok, label %started, label %failed
started:
  %thread = load ptr, ptr %slot
  ret ptr %thread
failed:
  ret ptr null
}

define internal void @parallel.wait(ptr %thread) {
  %status = call i32 @pthread_join(ptr %thread, ptr null)
  %ok = icmp eq i32 %status, 0
  br i1 %ok, label %done, label %fail
fail:
  call void @host.abort()
  unreachable
done:
  ret void
}
