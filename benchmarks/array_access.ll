; These private test hooks live in the Eidos compilation unit. They expose
; only uniquely owned test buffers while no Eidos function is running.
define ptr @bench_data(ptr %xs) {
  %len = getelementptr %header, ptr %xs, i64 1
  %data = getelementptr i64, ptr %len, i64 1
  ret ptr %data
}

define void @bench_release(ptr %xs) {
  %head = call ptr @rc.release(ptr %xs, ptr null)
  call void @rc.drain(ptr %head)
  ret void
}
