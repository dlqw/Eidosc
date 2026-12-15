define internal i64 @rc.count(ptr %p) alwaysinline {
  %n = load i64, ptr %p
  ret i64 %n
}

define internal void @rc.increment(ptr %p, i64 %old) alwaysinline {
  %new = add i64 %old, 1
  %overflow = icmp eq i64 %new, -1
  br i1 %overflow, label %fail, label %save
save:
  store i64 %new, ptr %p
  ret void
fail:
  call void @host.abort()
  unreachable
}

define internal i1 @rc.decrement(ptr %p, i64 %old) alwaysinline {
  %new = sub i64 %old, 1
  store i64 %new, ptr %p
  %last = icmp eq i64 %new, 0
  ret i1 %last
}
