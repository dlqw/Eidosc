; Both inputs remain live throughout the two passes. An exact allocation
; avoids repeated growth and lets the second pass copy whole UTF-8 slices.
define internal ptr @text.append(ptr %dest, ptr %s) alwaysinline {
  %src = call ptr @text.data(ptr %s)
  %size = call i64 @text.length(ptr %s)
  call void @llvm.memcpy.p0.p0.i64(ptr %dest, ptr %src, i64 %size, i1 false)
  %end = getelementptr i8, ptr %dest, i64 %size
  ret ptr %end
}

define internal ptr @Text.join(ptr %sep, ptr %xs) {
entry:
  %n = call i64 @text.length(ptr %xs)
  %data = call ptr @text.data(ptr %xs)
  %stride = call i64 @text.length(ptr %sep)
  %empty = icmp eq i64 %n, 0
  %less = sub i64 %n, 1
  %gaps = select i1 %empty, i64 0, i64 %less
  %pair = call {i64, i1} @llvm.umul.with.overflow.i64(i64 %gaps, i64 %stride)
  %bytes = extractvalue {i64, i1} %pair, 0
  %overflow = extractvalue {i64, i1} %pair, 1
  br i1 %overflow, label %fail, label %measure
measure:
  %i = phi i64 [ 0, %entry ], [ %next, %item ]
  %total = phi i64 [ %bytes, %entry ], [ %sum, %item ]
  %done = icmp eq i64 %i, %n
  br i1 %done, label %allocate, label %item
item:
  %slot = getelementptr ptr, ptr %data, i64 %i
  %s = load ptr, ptr %slot, align 1
  %len = call i64 @text.length(ptr %s)
  %sum = add i64 %total, %len
  %wrapped = icmp ult i64 %sum, %total
  %next = add i64 %i, 1
  br i1 %wrapped, label %fail, label %measure
fail:
  call void @host.abort()
  unreachable
allocate:
  %out = call ptr @text.allocate(i64 %total)
  %start = call ptr @text.data(ptr %out)
  br i1 %empty, label %exit, label %copy
copy:
  %j = phi i64 [ 0, %allocate ], [ %inc, %delimiter ]
  %dest = phi ptr [ %start, %allocate ], [ %after, %delimiter ]
  %addr = getelementptr ptr, ptr %data, i64 %j
  %text = load ptr, ptr %addr, align 1
  %end = call ptr @text.append(ptr %dest, ptr %text)
  %inc = add i64 %j, 1
  %last = icmp eq i64 %inc, %n
  br i1 %last, label %exit, label %delimiter
delimiter:
  %after = call ptr @text.append(ptr %end, ptr %sep)
  br label %copy
exit:
  ret ptr %out
}
