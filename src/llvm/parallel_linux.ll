declare i32 @get_nprocs()

define internal i32 @parallel.cpus() {
  %n = call i32 @get_nprocs()
  ret i32 %n
}
