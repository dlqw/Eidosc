; Only this target adapter names the OS imports or syscall registers.
define internal i32 @os.Process.id({} %unit) {
  %raw = call i64 asm sideeffect "svc #0", "={x0},{x8},~{memory},~{cc}"(i64 172)
  %pid = trunc i64 %raw to i32
  ret i32 %pid
}
define internal {} @os.Thread.sleepMillis(i32 %ms) {
  %time = alloca [2 x i64], align 8
  %ns = getelementptr i64, ptr %time, i64 1
  %wide = zext i32 %ms to i64
  %seconds = udiv i64 %wide, 1000
  %rem = urem i64 %wide, 1000
  %nanos = mul i64 %rem, 1000000
  store i64 %seconds, ptr %time
  store i64 %nanos, ptr %ns
  br label %sleep
sleep:
  %status = call i64 asm sideeffect "svc #0", "={x0},{x8},0,{x1},~{memory},~{cc}"(i64 101, ptr %time, ptr %time)
  %interrupted = icmp eq i64 %status, -4
  br i1 %interrupted, label %sleep, label %done
done:
  ret {} zeroinitializer
}
