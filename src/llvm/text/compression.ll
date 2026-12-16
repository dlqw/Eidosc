declare i32 @eidos_rt_codec_size(i32, i64, ptr, i64, ptr)
declare i32 @eidos_rt_codec(i32, ptr, i64, ptr, i64, ptr)

define internal {i32,i64,ptr} @Compression.run(i32 %mode, i64 %limit, ptr %input) {
entry:
  %count = alloca i64
  %data = call ptr @text.data(ptr %input)
  %size = call i64 @text.length(ptr %input)
  %first = call i32 @eidos_rt_codec_size(i32 %mode, i64 %limit, ptr %data, i64 %size, ptr %count)
  %ok = icmp eq i32 %first, 0
  br i1 %ok, label %fill, label %error
fill:
  %n = load i64, ptr %count
  %buffer = call ptr @text.allocate(i64 %n)
  %dest = call ptr @text.data(ptr %buffer)
  %second = call i32 @eidos_rt_codec(i32 %mode, ptr %data, i64 %size, ptr %dest, i64 %n, ptr %count)
  %valid = icmp eq i32 %second, 0
  br i1 %valid, label %success, label %release
success:
  %result = insertvalue {i32,i64,ptr} zeroinitializer, ptr %buffer, 2
  ret {i32,i64,ptr} %result
release:
  %released = call ptr @rc.release(ptr %buffer, ptr null)
  call void @rc.drain(ptr %released)
  br label %error
error:
  %status = phi i32 [%first, %entry], [%second, %release]
  %index = load i64, ptr %count
  %empty = call ptr @text.allocate(i64 0)
  %r0 = insertvalue {i32,i64,ptr} poison, i32 %status, 0
  %r1 = insertvalue {i32,i64,ptr} %r0, i64 %index, 1
  %r2 = insertvalue {i32,i64,ptr} %r1, ptr %empty, 2
  ret {i32,i64,ptr} %r2
}
