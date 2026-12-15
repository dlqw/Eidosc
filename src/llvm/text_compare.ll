; Compare complete UTF-8 byte slices, including embedded zero bytes.
define internal i32 @text.compare(ptr %x, ptr %y) {
entry:
  %lx = getelementptr %header, ptr %x, i64 1
  %ly = getelementptr %header, ptr %y, i64 1
  %nx = load i64, ptr %lx, align 1
  %ny = load i64, ptr %ly, align 1
  %shorter = icmp ult i64 %nx, %ny
  %common = select i1 %shorter, i64 %nx, i64 %ny
  %left = getelementptr i64, ptr %lx, i64 1
  %right = getelementptr i64, ptr %ly, i64 1
  br label %test
test:
  %i = phi i64 [ 0, %entry ], [ %next, %read ]
  %end = icmp eq i64 %i, %common
  br i1 %end, label %length, label %read
read:
  %a = getelementptr i8, ptr %left, i64 %i
  %b = getelementptr i8, ptr %right, i64 %i
  %u = load i8, ptr %a
  %v = load i8, ptr %b
  %equal = icmp eq i8 %u, %v
  %next = add i64 %i, 1
  br i1 %equal, label %test, label %mismatch
mismatch:
  %uw = zext i8 %u to i32
  %vw = zext i8 %v to i32
  %diff = sub i32 %uw, %vw
  ret i32 %diff
length:
  %same = icmp eq i64 %nx, %ny
  %order = select i1 %shorter, i32 -1, i32 1
  %result = select i1 %same, i32 0, i32 %order
  ret i32 %result
}
