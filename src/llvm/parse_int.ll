; Decimal i32 parser. The accumulator is bounded at every iteration, so
; checking after a multiply-add in i64 cannot itself overflow.
define internal {i1,i32} @text.parse(ptr %text) {
entry:
  %length = getelementptr %header, ptr %text, i64 1
  %n = load i64, ptr %length, align 1
  %empty = icmp eq i64 %n, 0
  br i1 %empty, label %invalid, label %sign
sign:
  %bytes = getelementptr i64, ptr %length, i64 1
  %first = load i8, ptr %bytes
  %negative = icmp eq i8 %first, 45
  %plus = icmp eq i8 %first, 43
  %has.sign = or i1 %negative, %plus
  %start = zext i1 %has.sign to i64
  %limit = select i1 %negative, i64 2147483648, i64 2147483647
  %no.digits = icmp eq i64 %start, %n
  br i1 %no.digits, label %invalid, label %read
read:
  %pos = phi i64 [ %start, %sign ], [ %next, %advance ]
  %value = phi i64 [ 0, %sign ], [ %sum, %advance ]
  %addr = getelementptr i8, ptr %bytes, i64 %pos
  %char = load i8, ptr %addr
  %digit = sub i8 %char, 48
  %bad = icmp ugt i8 %digit, 9
  %wide = zext i8 %digit to i64
  %shift = mul i64 %value, 10
  %sum = add i64 %shift, %wide
  %too.large = icmp ugt i64 %sum, %limit
  %failed = or i1 %bad, %too.large
  br i1 %failed, label %invalid, label %advance
advance:
  %next = add i64 %pos, 1
  %end = icmp eq i64 %next, %n
  br i1 %end, label %finish, label %read
finish:
  %bits = trunc i64 %sum to i32
  %negated = sub i32 0, %bits
  %signed = select i1 %negative, i32 %negated, i32 %bits
  %result = insertvalue {i1,i32} {i1 true, i32 0}, i32 %signed, 1
  ret {i1,i32} %result
invalid:
  ret {i1,i32} zeroinitializer
}
