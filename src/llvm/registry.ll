; External state contains only an unsigned token. The signature is an
; address-significant private symbol, never a pointer supplied by the caller.
%callback.node = type { ptr, i64, ptr, {ptr,ptr} }
@callback.sequence = internal global i64 0, align 8
@callback.heads = internal global [256 x ptr] zeroinitializer, align 64
@callback.locks = internal global [256 x i8] zeroinitializer, align 64

define internal i64 @callback.next() {
entry:
  %start = load atomic i64, ptr @callback.sequence monotonic, align 8
  br label %loop
loop:
  %old = phi i64 [ %start, %entry ], [ %prior, %reserve ]
  %exhausted = icmp eq i64 %old, -1
  br i1 %exhausted, label %fail, label %reserve
reserve:
  %id = add i64 %old, 1
  %pair = cmpxchg ptr @callback.sequence, i64 %old, i64 %id monotonic monotonic
  %prior = extractvalue {i64,i1} %pair, 0
  %ok = extractvalue {i64,i1} %pair, 1
  br i1 %ok, label %done, label %loop
done:
  ret i64 %id
fail:
  ret i64 0
}

define internal void @callback.lock(ptr %lock) {
entry:
  br label %try
try:
  %pair = cmpxchg ptr %lock, i8 0, i8 1 acquire monotonic
  %ok = extractvalue {i8,i1} %pair, 1
  br i1 %ok, label %done, label %wait
wait:
  %current = load atomic i8, ptr %lock monotonic, align 1
  %free = icmp eq i8 %current, 0
  br i1 %free, label %try, label %wait
done:
  ret void
}

; The registry consumes the closure on both success and failure.
define internal i64 @callback.insert(ptr %type, {ptr,ptr} %f) {
entry:
  %env = extractvalue {ptr,ptr} %f, 1
  %id = call i64 @callback.next()
  %invalid = icmp eq i64 %id, 0
  br i1 %invalid, label %fail, label %allocate
allocate:
  %bytes = ptrtoint ptr getelementptr (%callback.node, ptr null, i64 1) to i64
  %node = call ptr @host.allocate(i64 %bytes)
  %null = icmp eq ptr %node, null
  br i1 %null, label %fail, label %publish
publish:
  call void @rc.publish(ptr %env)
  %a = insertvalue %callback.node zeroinitializer, i64 %id, 1
  %b = insertvalue %callback.node %a, ptr %type, 2
  %c = insertvalue %callback.node %b, {ptr,ptr} %f, 3
  %bucket = and i64 %id, 255
  %lock = getelementptr [256 x i8], ptr @callback.locks, i64 0, i64 %bucket
  %head = getelementptr [256 x ptr], ptr @callback.heads, i64 0, i64 %bucket
  call void @callback.lock(ptr %lock)
  %next = load ptr, ptr %head
  %value = insertvalue %callback.node %c, ptr %next, 0
  store %callback.node %value, ptr %node
  store ptr %node, ptr %head
  store atomic i8 0, ptr %lock release, align 1
  ret i64 %id
fail:
  %work = call ptr @rc.release(ptr %env, ptr null)
  call void @rc.drain(ptr %work)
  ret i64 0
}

; A successful lookup reserves an independent reference before unlocking.
; Removal transfers the registry's own reference. Run no user code, allocator
; or destructor in a locked section. The first field is the next link.
define internal {ptr,ptr} @callback.acquire(i64 %id, ptr %type, i1 %remove) {
entry:
  %bucket = and i64 %id, 255
  %lock = getelementptr [256 x i8], ptr @callback.locks, i64 0, i64 %bucket
  %head = getelementptr [256 x ptr], ptr @callback.heads, i64 0, i64 %bucket
  call void @callback.lock(ptr %lock)
  br label %loop
loop:
  %link = phi ptr [ %head, %entry ], [ %node, %check ]
  %node = load ptr, ptr %link
  %end = icmp eq ptr %node, null
  br i1 %end, label %missing, label %check
check:
  %record = load %callback.node, ptr %node
  %token = extractvalue %callback.node %record, 1
  %matches = icmp eq i64 %token, %id
  br i1 %matches, label %validate, label %loop
validate:
  %key = extractvalue %callback.node %record, 2
  %valid = icmp eq ptr %key, %type
  br i1 %valid, label %found, label %missing
found:
  %f = extractvalue %callback.node %record, 3
  br i1 %remove, label %unlink, label %retain
retain:
  %env = extractvalue {ptr,ptr} %f, 1
  call void @rc.dup(ptr %env)
  store atomic i8 0, ptr %lock release, align 1
  ret {ptr,ptr} %f
unlink:
  %next = extractvalue %callback.node %record, 0
  store ptr %next, ptr %link
  store atomic i8 0, ptr %lock release, align 1
  call void @host.free(ptr %node)
  ret {ptr,ptr} %f
missing:
  store atomic i8 0, ptr %lock release, align 1
  ret {ptr,ptr} zeroinitializer
}

define internal i1 @callback.remove(i64 %id, ptr %type) {
  %f = call {ptr,ptr} @callback.acquire(i64 %id, ptr %type, i1 true)
  %entry = extractvalue {ptr,ptr} %f, 0
  %env = extractvalue {ptr,ptr} %f, 1
  %work = call ptr @rc.release(ptr %env, ptr null)
  call void @rc.drain(ptr %work)
  %ok = icmp ne ptr %entry, null
  ret i1 %ok
}
