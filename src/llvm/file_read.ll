; The stream fills the unused suffix of an unpublished Array(u8).
; A short successful fread means EOF. Negative lengths never touch the stream.
declare i64 @eidos_rt_read_block(ptr, ptr, i64)

; %prior is either null or an exclusive buffer from a previous read
; with the same positive limit, lent only to a proven read-only step.
define internal ptr @file.read(ptr %file, i64 %limit, ptr %prior) {
entry:
  %probe = alloca i8
  %negative = icmp slt i64 %limit, 0
  br i1 %negative, label %invalid, label %choose
invalid:
  ret ptr null
choose:
  %fresh = icmp eq ptr %prior, null
  br i1 %fresh, label %start, label %reuse
reuse:
  %slot = getelementptr %header, ptr %prior, i32 0, i32 1
  %saved = load i64, ptr %slot
  br label %fill
start:
  %first = call i64 @llvm.umin.i64(i64 %limit, i64 4096)
  %initial = call ptr @text.allocate(i64 %first)
  %empty = icmp eq i64 %first, 0
  br i1 %empty, label %zero, label %fill
zero:
  ret ptr %initial
fill:
  %buffer = phi ptr [ %initial, %start ], [ %new, %save ], [ %prior, %reuse ]
  %cap = phi i64 [ %first, %start ], [ %next, %save ], [ %saved, %reuse ]
  %pos = phi i64 [ 0, %start ], [ %advanced, %save ], [ 0, %reuse ]
  %data = call ptr @text.data(ptr %buffer)
  %dst = getelementptr i8, ptr %data, i64 %pos
  %room = sub i64 %cap, %pos
  %n = call i64 @eidos_rt_read_block(ptr %file, ptr %dst, i64 %room)
  %failed = icmp slt i64 %n, 0
  br i1 %failed, label %discard, label %check
discard:
  %pending = call ptr @rc.release(ptr %buffer, ptr null)
  call void @rc.drain(ptr %pending)
  ret ptr null
check:
  %len = add i64 %pos, %n
  %short = icmp ult i64 %n, %room
  %full = icmp eq i64 %len, %limit
  %done = or i1 %short, %full
  br i1 %done, label %publish, label %probe.next
probe.next:
  ; A full read does not imply more input. Check before requesting a
  ; larger buffer and preserve the byte even on a non-seekable stream.
  %extra = call i64 @eidos_rt_read_block(ptr %file, ptr %probe, i64 1)
  switch i64 %extra, label %grow [ i64 0, label %publish i64 -1, label %discard ]
publish:
  %length = getelementptr %header, ptr %buffer, i64 1
  store i64 %len, ptr %length, align 1
  ret ptr %buffer
grow:
  %double = shl i64 %cap, 1
  %next = call i64 @llvm.umin.i64(i64 %limit, i64 %double)
  %size = call i64 @array.size(i64 %next, i64 1)
  %too.large = icmp slt i64 %size, 0
  br i1 %too.large, label %discard, label %resize
resize:
  %new = call ptr @host.resize(ptr %buffer, i64 %size)
  %oom = icmp eq ptr %new, null
  br i1 %oom, label %discard, label %save
save:
  %capacity = getelementptr %header, ptr %new, i32 0, i32 1
  store i64 %next, ptr %capacity
  %first.extra = load i8, ptr %probe
  %resized = call ptr @text.data(ptr %new)
  %offset = getelementptr i8, ptr %resized, i64 %cap
  store i8 %first.extra, ptr %offset
  %advanced = add i64 %cap, 1
  br label %fill
}
