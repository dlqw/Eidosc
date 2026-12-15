define internal i64 @text.length(ptr %s) alwaysinline {
  %p = getelementptr %header, ptr %s, i64 1
  %n = load i64, ptr %p, align 1
  ret i64 %n
}

define internal ptr @text.data(ptr %s) alwaysinline {
  %p = getelementptr %header, ptr %s, i64 1
  %data = getelementptr i64, ptr %p, i64 1
  ret ptr %data
}
