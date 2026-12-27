; Compare unsigned UTF-8 bytes without assuming alignment or padding.
; A partial final word overlaps an already equal prefix. Every load
; stays inside both buffers, including buffers with embedded zeros.
declare i64 @llvm.bswap.i64(i64)

define internal i32 @text.compare(ptr nocapture readonly %x, ptr nocapture readonly %y) nounwind willreturn readonly {
entry:
  %lx = getelementptr %header, ptr %x, i64 1
  %ly = getelementptr %header, ptr %y, i64 1
  %nx = load i64, ptr %lx, align 1
  %ny = load i64, ptr %ly, align 1
  %shorter = icmp ult i64 %nx, %ny
  %common = select i1 %shorter, i64 %nx, i64 %ny
  %left = getelementptr i64, ptr %lx, i64 1
  %right = getelementptr i64, ptr %ly, i64 1
  %wide = icmp uge i64 %common, 8
  %last = sub i64 %common, 8
  br i1 %wide, label %words, label %short
words:
  %sign = call fastcc i32 @text.word.order(ptr %left, ptr %right, i64 %last)
  %match = icmp eq i32 %sign, 0
  br i1 %match, label %length, label %ordered
ordered:
  ret i32 %sign
short:
  ; The common prefix fits in seven bytes. Keep each short read
  ; behind its own length check without a loop back edge.
  %done0 = icmp eq i64 %common, 0
  br i1 %done0, label %length, label %read0
read0:
  %p0 = getelementptr i8, ptr %left, i64 0
  %q0 = getelementptr i8, ptr %right, i64 0
  %s0 = load i8, ptr %p0
  %t0 = load i8, ptr %q0
  %matches0 = icmp eq i8 %s0, %t0
  br i1 %matches0, label %short1, label %mismatch
short1:
  %done1 = icmp eq i64 %common, 1
  br i1 %done1, label %length, label %read1
read1:
  %p1 = getelementptr i8, ptr %left, i64 1
  %q1 = getelementptr i8, ptr %right, i64 1
  %s1 = load i8, ptr %p1
  %t1 = load i8, ptr %q1
  %matches1 = icmp eq i8 %s1, %t1
  br i1 %matches1, label %short2, label %mismatch
short2:
  %done2 = icmp eq i64 %common, 2
  br i1 %done2, label %length, label %read2
read2:
  %p2 = getelementptr i8, ptr %left, i64 2
  %q2 = getelementptr i8, ptr %right, i64 2
  %s2 = load i8, ptr %p2
  %t2 = load i8, ptr %q2
  %matches2 = icmp eq i8 %s2, %t2
  br i1 %matches2, label %short3, label %mismatch
short3:
  %done3 = icmp eq i64 %common, 3
  br i1 %done3, label %length, label %read3
read3:
  %p3 = getelementptr i8, ptr %left, i64 3
  %q3 = getelementptr i8, ptr %right, i64 3
  %s3 = load i8, ptr %p3
  %t3 = load i8, ptr %q3
  %matches3 = icmp eq i8 %s3, %t3
  br i1 %matches3, label %short4, label %mismatch
short4:
  %done4 = icmp eq i64 %common, 4
  br i1 %done4, label %length, label %read4
read4:
  %p4 = getelementptr i8, ptr %left, i64 4
  %q4 = getelementptr i8, ptr %right, i64 4
  %s4 = load i8, ptr %p4
  %t4 = load i8, ptr %q4
  %matches4 = icmp eq i8 %s4, %t4
  br i1 %matches4, label %short5, label %mismatch
short5:
  %done5 = icmp eq i64 %common, 5
  br i1 %done5, label %length, label %read5
read5:
  %p5 = getelementptr i8, ptr %left, i64 5
  %q5 = getelementptr i8, ptr %right, i64 5
  %s5 = load i8, ptr %p5
  %t5 = load i8, ptr %q5
  %matches5 = icmp eq i8 %s5, %t5
  br i1 %matches5, label %short6, label %mismatch
short6:
  %done6 = icmp eq i64 %common, 6
  br i1 %done6, label %length, label %read6
read6:
  %p6 = getelementptr i8, ptr %left, i64 6
  %q6 = getelementptr i8, ptr %right, i64 6
  %s6 = load i8, ptr %p6
  %t6 = load i8, ptr %q6
  %matches6 = icmp eq i8 %s6, %t6
  br i1 %matches6, label %length, label %mismatch
mismatch:
  %ua = phi i8 [ %s0, %read0 ], [ %s1, %read1 ], [ %s2, %read2 ], [ %s3, %read3 ], [ %s4, %read4 ], [ %s5, %read5 ], [ %s6, %read6 ]
  %vb = phi i8 [ %t0, %read0 ], [ %t1, %read1 ], [ %t2, %read2 ], [ %t3, %read3 ], [ %t4, %read4 ], [ %t5, %read5 ], [ %t6, %read6 ]
  %first = zext i8 %ua to i32
  %second = zext i8 %vb to i32
  %diff = sub i32 %first, %second
  ret i32 %diff
length:
  %same = icmp eq i64 %nx, %ny
  %order = select i1 %shorter, i32 -1, i32 1
  %result = select i1 %same, i32 0, i32 %order
  ret i32 %result
}

; Skip equal 32-byte blocks. When the block differs, scan it in
; eight-byte words to find the first mismatch. The last readable
; word begins at common - 8, even when fewer than eight bytes remain.
define internal fastcc i32 @text.word.order(ptr nocapture readonly %left, ptr nocapture readonly %right, i64 %last) noinline nounwind willreturn readonly {
start:
  %same = icmp eq ptr %left, %right
  br i1 %same, label %equal, label %pick
pick:
  %limit = sub i64 %last, 24
  %bulk = icmp uge i64 %last, 24
  br i1 %bulk, label %batch, label %words
batch:
  %j = phi i64 [ 0, %pick ], [ %next.block, %accepted ]
  %c = getelementptr i8, ptr %left, i64 %j
  %d = getelementptr i8, ptr %right, i64 %j
  %block.left = load i256, ptr %c, align 1
  %block.right = load i256, ptr %d, align 1
  %same.block = icmp eq i256 %block.left, %block.right
  br i1 %same.block, label %accepted, label %words
accepted:
  %next.block = add i64 %j, 32
  %room = icmp ule i64 %next.block, %limit
  %inside = icmp ult i64 %next.block, %last
  %final = select i1 %inside, i64 %next.block, i64 %last
  br i1 %room, label %batch, label %words
words:
  %offset = phi i64 [ 0, %pick ], [ %j, %batch ], [ %final, %accepted ], [ %advance, %continue ]
  %a = getelementptr i8, ptr %left, i64 %offset
  %b = getelementptr i8, ptr %right, i64 %offset
  %u = load i64, ptr %a, align 1
  %v = load i64, ptr %b, align 1
  %agree = icmp eq i64 %u, %v
  br i1 %agree, label %continue, label %different
continue:
  %finished = icmp eq i64 %offset, %last
  %next = add i64 %offset, 8
  %more = icmp ult i64 %next, %last
  %advance = select i1 %more, i64 %next, i64 %last
  br i1 %finished, label %equal, label %words
different:
  ; The supported targets are little-endian. Reverse the bytes so
  ; the first differing byte determines the unsigned lexical order.
  %au = call i64 @llvm.bswap.i64(i64 %u)
  %bv = call i64 @llvm.bswap.i64(i64 %v)
  %less = icmp ult i64 %au, %bv
  %result.w = select i1 %less, i32 -1, i32 1
  ret i32 %result.w
equal:
  ret i32 0
}

; Equality can reject different lengths without reading either payload.
; Short keys (including literal patterns) use a bounded pair of loads.
define internal i1 @text.equal(ptr nocapture readonly %x, ptr nocapture readonly %y) nounwind willreturn readonly {
entry:
  %same = icmp eq ptr %x, %y
  br i1 %same, label %equal, label %inspect
inspect:
  %lx = getelementptr %header, ptr %x, i64 1
  %ly = getelementptr %header, ptr %y, i64 1
  %nx = load i64, ptr %lx, align 1
  %ny = load i64, ptr %ly, align 1
  %length = icmp eq i64 %nx, %ny
  br i1 %length, label %sizes, label %different
sizes:
  %left = getelementptr i64, ptr %lx, i64 1
  %right = getelementptr i64, ptr %ly, i64 1
  %long = icmp uge i64 %nx, 8
  br i1 %long, label %words, label %short
words:
  %last = sub i64 %nx, 8
  %sign = call fastcc i32 @text.word.order(ptr %left, ptr %right, i64 %last)
  %match = icmp eq i32 %sign, 0
  ret i1 %match
short:
  %four = icmp uge i64 %nx, 4
  br i1 %four, label %half, label %small
half:
  %last4 = sub i64 %nx, 4
  %a4 = getelementptr i8, ptr %left, i64 %last4
  %b4 = getelementptr i8, ptr %right, i64 %last4
  %lh4 = load i32, ptr %left, align 1
  %rh4 = load i32, ptr %right, align 1
  %lt4 = load i32, ptr %a4, align 1
  %rt4 = load i32, ptr %b4, align 1
  %head4 = icmp eq i32 %lh4, %rh4
  %tail4 = icmp eq i32 %lt4, %rt4
  %eq4 = and i1 %head4, %tail4
  ret i1 %eq4
small:
  %two = icmp uge i64 %nx, 2
  br i1 %two, label %pair, label %tiny
pair:
  %last2 = sub i64 %nx, 2
  %a2 = getelementptr i8, ptr %left, i64 %last2
  %b2 = getelementptr i8, ptr %right, i64 %last2
  %lh2 = load i16, ptr %left, align 1
  %rh2 = load i16, ptr %right, align 1
  %lt2 = load i16, ptr %a2, align 1
  %rt2 = load i16, ptr %b2, align 1
  %head2 = icmp eq i16 %lh2, %rh2
  %tail2 = icmp eq i16 %lt2, %rt2
  %eq2 = and i1 %head2, %tail2
  ret i1 %eq2
tiny:
  %empty = icmp eq i64 %nx, 0
  br i1 %empty, label %equal, label %byte
byte:
  %a = load i8, ptr %left
  %b = load i8, ptr %right
  %eq1 = icmp eq i8 %a, %b
  ret i1 %eq1
equal:
  ret i1 true
different:
  ret i1 false
}
