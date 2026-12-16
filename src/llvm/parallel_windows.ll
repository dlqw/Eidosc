declare i64 @_beginthreadex(ptr, i32, ptr, ptr, i32, ptr)
declare i32 @WaitForSingleObject(ptr, i32)
declare i32 @CloseHandle(ptr)

declare i32 @GetActiveProcessorCount(i16)
define internal i32 @parallel.cpus() {
  %count = call i32 @GetActiveProcessorCount(i16 -1)
  ret i32 %count
}

define internal ptr @parallel.launch(ptr %worker, ptr %ctx) {
  %handle = call i64 @_beginthreadex(ptr null, i32 0, ptr %worker, ptr %ctx, i32 0, ptr null)
  %thread = inttoptr i64 %handle to ptr
  ret ptr %thread
}

define internal void @parallel.wait(ptr %thread) {
  %status = call i32 @WaitForSingleObject(ptr %thread, i32 -1)
  %closed = call i32 @CloseHandle(ptr %thread)
  %success = icmp eq i32 %status, 0
  %released = icmp ne i32 %closed, 0
  %ok = and i1 %success, %released
  br i1 %ok, label %done, label %fail
fail:
  call void @host.abort()
  unreachable
done:
  ret void
}
