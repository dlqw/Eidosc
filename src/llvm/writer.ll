; A null sink writes to stdout. Other sinks point to an unpublished
; byte buffer that becomes a Text only after the last byte is written.
define internal ptr @write.destroy(ptr %cell, ptr %rest, ptr %visit) {
  ret ptr %rest
}
define internal void @write.start(ptr %slot) {
  %cell = call ptr @rc.allocate(ptr null, i64 32, ptr @write.destroy)
  %cap = getelementptr %header, ptr %cell, i32 0, i32 1
  store i64 0, ptr %cap
  %len = getelementptr %header, ptr %cell, i64 1
  store i64 0, ptr %len
  store %builder zeroinitializer, ptr %slot
  store ptr %cell, ptr %slot
  ret void
}
define internal {} @write.push(ptr %slot, i8 %item) {
entry:
  %old = load ptr, ptr %slot
  %cap.slot = getelementptr %builder, ptr %slot, i32 0, i32 1
  %cap = load i64, ptr %cap.slot
  %len = getelementptr %header, ptr %old, i64 1
  %n = load i64, ptr %len, align 1
  %full = icmp eq i64 %n, %cap
  br i1 %full, label %grow, label %insert
grow:
  %double = shl i64 %cap, 1
  %empty = icmp eq i64 %cap, 0
  %newcap = select i1 %empty, i64 1, i64 %double
  %overflow = icmp ule i64 %newcap, %cap
  br i1 %overflow, label %fail, label %resize
resize:
  %stride = ptrtoint ptr getelementptr (i8, ptr null, i64 1) to i64
  %size = call i64 @array.size(i64 %newcap, i64 %stride)
  %new = call ptr @host.resize(ptr %old, i64 %size)
  %oom = icmp eq ptr %new, null
  br i1 %oom, label %fail, label %save
fail:
  call void @host.abort()
  unreachable
save:
  store ptr %new, ptr %slot
  store i64 %newcap, ptr %cap.slot
  %capacity = getelementptr %header, ptr %new, i32 0, i32 1
  store i64 %newcap, ptr %capacity
  br label %insert
insert:
  %cell = phi ptr [ %old, %entry ], [ %new, %save ]
  %size.slot = getelementptr %header, ptr %cell, i64 1
  %data = getelementptr i64, ptr %size.slot, i64 1
  %addr = getelementptr i8, ptr %data, i64 %n
  store i8 %item, ptr %addr, align 1
  %next = add i64 %n, 1
  store i64 %next, ptr %size.slot, align 1
  ret {} zeroinitializer
}
define internal void @write.byte(ptr %sink, i32 %byte) {
  %stdout = icmp eq ptr %sink, null
  br i1 %stdout, label %print, label %append
append:
  %low = trunc i32 %byte to i8
  call {} @write.push(ptr %sink, i8 %low)
  ret void
print:
  call i32 @host.putchar(i32 %byte)
  ret void
}
