; The caller reserves a bounded table on its stack. Insert one index
; and the address of its result slot into the first n sorted entries.
define internal void @text.request(ptr %table, i64 %n, i64 %index, ptr %slot) alwaysinline {
entry:
  br label %loop
loop:
  %i = phi i64 [ %n, %entry ], [ %prev, %shift ]
  %dest = getelementptr {i64, ptr}, ptr %table, i64 %i
  %first = icmp eq i64 %i, 0
  br i1 %first, label %store, label %compare
compare:
  %prev = sub i64 %i, 1
  %row = getelementptr {i64, ptr}, ptr %table, i64 %prev
  %at = load i64, ptr %row
  %after = icmp ugt i64 %at, %index
  br i1 %after, label %shift, label %store
shift:
  %old = load {i64, ptr}, ptr %row
  store {i64, ptr} %old, ptr %dest
  br label %loop
store:
  store i64 %index, ptr %dest
  %address = getelementptr {i64, ptr}, ptr %dest, i32 0, i32 1
  store ptr %slot, ptr %address
  ret void
}
