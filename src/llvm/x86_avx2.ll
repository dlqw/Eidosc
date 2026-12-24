@eidos.avx2.state = internal global i8 0, align 1
define internal i1 @eidos.avx2.probe() noinline cold {
entry:
  %leaf = call {i32, i32, i32, i32} asm sideeffect "cpuid", "={ax},={bx},={cx},={dx},{ax},{cx},~{flags}"(i32 0, i32 0)
  %last = extractvalue {i32, i32, i32, i32} %leaf, 0
  %enough = icmp uge i32 %last, 7
  br i1 %enough, label %avx, label %no
avx:
  %cpu = call {i32, i32, i32, i32} asm sideeffect "cpuid", "={ax},={bx},={cx},={dx},{ax},{cx},~{flags}"(i32 1, i32 0)
  %ecx = extractvalue {i32, i32, i32, i32} %cpu, 2
  %enable = and i32 %ecx, 402653184
  %os = icmp eq i32 %enable, 402653184
  br i1 %os, label %osxsave, label %no
osxsave:
  %xcr = call {i32, i32} asm sideeffect "xgetbv", "={ax},={dx},{cx},~{flags}"(i32 0)
  %low = extractvalue {i32, i32} %xcr, 0
  %state = and i32 %low, 6
  %ymm = icmp eq i32 %state, 6
  br i1 %ymm, label %features, label %no
features:
  %ext = call {i32, i32, i32, i32} asm sideeffect "cpuid", "={ax},={bx},={cx},={dx},{ax},{cx},~{flags}"(i32 7, i32 0)
  %ebx = extractvalue {i32, i32, i32, i32} %ext, 1
  %flag = and i32 %ebx, 32
  %enabled = icmp ne i32 %flag, 0
  br label %publish
no:
  br label %publish
publish:
  %ok = phi i1 [false, %no], [%enabled, %features]
  %cache = select i1 %ok, i8 2, i8 1
  store atomic i8 %cache, ptr @eidos.avx2.state monotonic, align 1
  ret i1 %ok
}
; Avoid both the initial probe and the first use of the wide register
; file on short jobs. Once a long reduction has populated the cache,
; there is no need to inspect the input again on the dispatch path.
define internal i1 @eidos.avx2(ptr %array) alwaysinline {
entry:
  %state = load atomic i8, ptr @eidos.avx2.state monotonic, align 1
  %ready = icmp ne i8 %state, 0
  br i1 %ready, label %known, label %cold
cold:
  %missing = icmp eq ptr %array, null
  br i1 %missing, label %probe, label %length
length:
  %slot = getelementptr %header, ptr %array, i64 1
  %n = load i64, ptr %slot, align 1
  %short = icmp ule i64 %n, 8192
  br i1 %short, label %baseline, label %probe
baseline:
  ret i1 false
probe:
  %flag = call i1 @eidos.avx2.probe()
  ret i1 %flag
known:
  %ok = icmp eq i8 %state, 2
  ret i1 %ok
}
