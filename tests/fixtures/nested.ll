declare i32 @observed_cpus()
declare void @observed_completion()

define i32 @outstanding_permits() {
  %count = load atomic i32, ptr @parallel.active monotonic, align 4
  ret i32 %count
}
