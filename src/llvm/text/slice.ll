; Only called for offsets in [0, len]. Do not read the end sentinel.
define internal i1 @text.boundary(ptr %data, i64 %len, i64 %offset) {
  %end = icmp eq i64 %len, %offset
  br i1 %end, label %yes, label %read
yes:
  ret i1 true
read:
  %p = getelementptr i8, ptr %data, i64 %offset
  %byte = load i8, ptr %p
  %bits = and i8 %byte, -64
  %valid = icmp ne i8 %bits, -128
  ret i1 %valid
}
