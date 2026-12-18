; Only this target adapter names the OS imports or syscall registers.
declare i32 @GetCurrentProcessId()
define internal i32 @os.Process.id({} %unit) {
  %pid = call i32 @GetCurrentProcessId()
  ret i32 %pid
}
declare void @Sleep(i32)
define internal {} @os.Thread.sleepMillis(i32 %ms) {
entry:
  %infinite = icmp eq i32 %ms, -1
  br i1 %infinite, label %split, label %sleep
split:
  call void @Sleep(i32 -2)
  br label %sleep
sleep:
  %delay = phi i32 [ 1, %split ], [ %ms, %entry ]
  call void @Sleep(i32 %delay)
  ret {} zeroinitializer
}
