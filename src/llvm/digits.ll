; Print the full unsigned range without a platform-specific varargs ABI.
define internal void @write.digits(ptr %sink, i64 %n) {
  %more = icmp uge i64 %n, 10
  br i1 %more, label %prefix, label %last
prefix:
  %q = udiv i64 %n, 10
  call void @write.digits(ptr %sink, i64 %q)
  br label %last
last:
  %digit = urem i64 %n, 10
  %low = trunc i64 %digit to i32
  %char = add i32 %low, 48
  call void @write.byte(ptr %sink, i32 %char)
  ret void
}
define internal void @write.signed(ptr %sink, i64 %n) {
  %neg = icmp slt i64 %n, 0
  br i1 %neg, label %negative, label %positive
negative:
  call void @write.byte(ptr %sink, i32 45)
  %abs = sub i64 0, %n
  call void @write.digits(ptr %sink, i64 %abs)
  ret void
positive:
  call void @write.digits(ptr %sink, i64 %n)
  ret void
}
