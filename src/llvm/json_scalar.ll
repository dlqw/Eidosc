; Internal routines for the compact form of a derived JSON record.
; A zero offset always means retry the ordinary decoder from byte zero.
; The callers pass offsets into the same validated UTF-8 input.
define internal i64 @json.literal(ptr %data, i64 %n, i64 %pos, ptr %name) alwaysinline {
entry:
  %k = call i64 @text.length(ptr %name)
  %src = call ptr @text.data(ptr %name)
  %remain = sub i64 %n, %pos
  %fit = icmp uge i64 %remain, %k
  br i1 %fit, label %check, label %miss
check:
  %start = getelementptr i8, ptr %data, i64 %pos
  br label %loop
loop:
  %i = phi i64 [ 0, %check ], [ %next, %same ]
  %a = getelementptr i8, ptr %start, i64 %i
  %b = getelementptr i8, ptr %src, i64 %i
  %x = load i8, ptr %a, align 1
  %y = load i8, ptr %b, align 1
  %eq = icmp eq i8 %x, %y
  br i1 %eq, label %same, label %miss
same:
  %next = add nuw i64 %i, 1
  %done = icmp eq i64 %next, %k
  br i1 %done, label %ok, label %loop
ok:
  %end = add nuw i64 %pos, %k
  ret i64 %end
miss:
  ret i64 0
}

; Canonical nonnegative integers of up to 18 digits fit in i64.
; Reject a leading zero before scanning another digit. A delimiter
; check in the caller rejects fractions, exponents and extra digits.
define internal {i64, i64} @json.unsigned(ptr %data, i64 %n, i64 %pos) alwaysinline {
entry:
  %in = icmp ult i64 %pos, %n
  br i1 %in, label %head, label %miss
head:
  %start = getelementptr i8, ptr %data, i64 %pos
  %c = load i8, ptr %start, align 1
  %first = sub i8 %c, 48
  %ok = icmp ult i8 %first, 10
  br i1 %ok, label %digit, label %miss
digit:
  %v = zext i8 %first to i64
  %zero = icmp eq i8 %first, 0
  %stop = add i64 %pos, 18
  %short = icmp ult i64 %n, %stop
  %max = select i1 %short, i64 %n, i64 %stop
  %i = add nuw i64 %pos, 1
  br i1 %zero, label %done, label %loop
loop:
  %j = phi i64 [ %i, %digit ], [ %next, %more ]
  %acc = phi i64 [ %v, %digit ], [ %total, %more ]
  %full = icmp eq i64 %j, %max
  br i1 %full, label %done, label %read
read:
  %p = getelementptr i8, ptr %data, i64 %j
  %byte = load i8, ptr %p, align 1
  %d = sub i8 %byte, 48
  %num = icmp ult i8 %d, 10
  br i1 %num, label %more, label %done
more:
  %x = zext i8 %d to i64
  %ten = mul nuw nsw i64 %acc, 10
  %total = add nuw nsw i64 %ten, %x
  %next = add nuw i64 %j, 1
  br label %loop
done:
  %end = phi i64 [ %i, %digit ], [ %j, %loop ], [ %j, %read ]
  %value = phi i64 [ %v, %digit ], [ %acc, %loop ], [ %acc, %read ]
  %r = insertvalue {i64, i64} zeroinitializer, i64 %end, 0
  %out = insertvalue {i64, i64} %r, i64 %value, 1
  ret {i64, i64} %out
miss:
  ret {i64, i64} zeroinitializer
}

; The field prefix already consumed the opening quote. Both ends are
; ASCII delimiters, so the slice cannot split a UTF-8 code point.
define internal i64 @json.quoted(ptr %data, i64 %n, i64 %pos) alwaysinline {
entry:
  br label %loop
loop:
  %i = phi i64 [ %pos, %entry ], [ %next, %more ]
  %in = icmp ult i64 %i, %n
  br i1 %in, label %read, label %miss
read:
  %p = getelementptr i8, ptr %data, i64 %i
  %c = load i8, ptr %p, align 1
  %next = add nuw i64 %i, 1
  %end = icmp eq i8 %c, 34
  br i1 %end, label %done, label %more
more:
  %ordinary = icmp uge i8 %c, 32
  %plain = icmp ne i8 %c, 92
  %ok = and i1 %ordinary, %plain
  br i1 %ok, label %loop, label %miss
done:
  ret i64 %next
miss:
  ret i64 0
}
