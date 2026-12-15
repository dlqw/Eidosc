@parallel.ncpu = private constant [8 x i8] c"hw.ncpu\00"
declare i32 @sysctlbyname(ptr, ptr, ptr, ptr, i64)
define internal i32 @parallel.cpus() {
  %count = alloca i32
  %size = alloca i64
  store i32 1, ptr %count
  store i64 4, ptr %size
  %status = call i32 @sysctlbyname(ptr @parallel.ncpu, ptr %count, ptr %size, ptr null, i64 0)
  %ok = icmp eq i32 %status, 0
  %value = load i32, ptr %count
  %result = select i1 %ok, i32 %value, i32 1
  ret i32 %result
}
