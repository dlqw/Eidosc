; Grow an exclusively owned array once for the entire incoming slice.
; If doubling would overflow, try the exact requested count instead.
define internal ptr @array.extend(ptr %array, i64 %need, i64 %stride) {
entry:
  %slot = getelementptr %header, ptr %array, i32 0, i32 1
  %cap = load i64, ptr %slot, align 1
  %fits = icmp uge i64 %cap, %need
  br i1 %fits, label %same, label %grow
same:
  ret ptr %array
grow:
  %double = shl i64 %cap, 1
  %bigger = icmp uge i64 %double, %need
  %pair = call { i64, i1 } @llvm.umul.with.overflow.i64(i64 %double, i64 %stride)
  %bytes = extractvalue { i64, i1 } %pair, 0
  %overflow = extractvalue { i64, i1 } %pair, 1
  %large = icmp ugt i64 %bytes, -33
  %bad = or i1 %large, %overflow
  %growth = select i1 %bad, i1 false, i1 %bigger
  %next = select i1 %growth, i64 %double, i64 %need
  %size = call i64 @array.size(i64 %next, i64 %stride)
  %out = call ptr @host.resize(ptr %array, i64 %size)
  %oom = icmp eq ptr %out, null
  br i1 %oom, label %fail, label %done
fail:
  call void @host.abort()
  unreachable
done:
  %dest = getelementptr %header, ptr %out, i32 0, i32 1
  store i64 %next, ptr %dest, align 1
  ret ptr %out
}
