declare i64 @eidos_rt_net_capacity(i32, i64)
declare i32 @eidos_rt_net(i32, i64, ptr, i64, i16, i32, i64, ptr, i64, ptr, ptr, ptr)

define internal {i32,i64,ptr,ptr} @Net.request(i32 %mode, i64 %socket, ptr %host, i16 %port, i32 %ms, i64 %limit, ptr %input) {
  %info = alloca [3 x i64]
  %peer = alloca [48 x i8]
  %data = call ptr @text.data(ptr %input)
  %len = call i64 @text.length(ptr %input)
  ; A retried stream write consumes a suffix of the same borrowed array.
  ; Keep the platform ABI unchanged and report progress for this call only.
  %writing = icmp eq i32 %mode, 5
  %start = select i1 %writing, i64 %limit, i64 0
  %valid = icmp ule i64 %start, %len
  %offset = select i1 %valid, i64 %start, i64 %len
  %suffix = getelementptr i8, ptr %data, i64 %offset
  %remaining = sub i64 %len, %offset
  %capacity = select i1 %writing, i64 0, i64 %limit
  %address = call ptr @text.data(ptr %host)
  %size = call i64 @text.length(ptr %host)
  %n = call i64 @eidos_rt_net_capacity(i32 %mode, i64 %limit)
  %buffer = call ptr @text.allocate(i64 %n)
  %dest = call ptr @text.data(ptr %buffer)
  %code = call i32 @eidos_rt_net(i32 %mode, i64 %socket, ptr %address, i64 %size, i16 %port, i32 %ms, i64 %capacity, ptr %suffix, i64 %remaining, ptr %dest, ptr %peer, ptr %info)
  %value = load i64, ptr %info
  %used_ptr = getelementptr i64, ptr %info, i64 1
  %used = load i64, ptr %used_ptr
  %length = getelementptr %header, ptr %buffer, i64 1
  store i64 %used, ptr %length, align 1
  %peer_size_ptr = getelementptr i64, ptr %info, i64 2
  %peer_size = load i64, ptr %peer_size_ptr
  %remote = call ptr @text.copy(ptr %peer, i64 %peer_size)
  %r0 = insertvalue {i32,i64,ptr,ptr} poison, i32 %code, 0
  %r1 = insertvalue {i32,i64,ptr,ptr} %r0, i64 %value, 1
  %r2 = insertvalue {i32,i64,ptr,ptr} %r1, ptr %remote, 2
  %r3 = insertvalue {i32,i64,ptr,ptr} %r2, ptr %buffer, 3
  ret {i32,i64,ptr,ptr} %r3
}
