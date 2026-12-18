; A finite number is an unsigned significand times a power of two,
; with a separate sign. The bit pattern of a subnormal has exponent 0
; but its least significant bit has the same weight as for exponent 1.
define internal { i128, i32 } @ed.fma.parts(i64 %bits, i64 %frac, i32 %offset) alwaysinline {
  %e = lshr i64 %bits, %frac
  %exp = trunc i64 %e to i32
  %sub = icmp eq i32 %exp, 0
  %biased = select i1 %sub, i32 1, i32 %exp
  %scale = sub i32 %biased, %offset
  %unit = shl i64 1, %frac
  %mask = sub i64 %unit, 1
  %low = and i64 %bits, %mask
  %high = select i1 %sub, i64 0, i64 %unit
  %mantissa = or i64 %low, %high
  %m = zext i64 %mantissa to i128
  %pair = insertvalue { i128, i32 } poison, i128 %m, 0
  %result = insertvalue { i128, i32 } %pair, i32 %scale, 1
  ret { i128, i32 } %result
}

; Preserve the information that nonzero bits were discarded, even for
; an exponent gap larger than the register. Both inputs have their top
; bit at 125. Gaps small enough for cancellation lose no product bits.
define internal i128 @ed.fma.align(i128 %n, i32 %gap) alwaysinline {
  %far = icmp uge i32 %gap, 126
  %count = select i1 %far, i32 126, i32 %gap
  %shift = zext i32 %count to i128
  %q = lshr i128 %n, %shift
  %back = shl i128 %q, %shift
  %lost = icmp ne i128 %n, %back
  %sticky = zext i1 %lost to i128
  %out = or i128 %q, %sticky
  ret i128 %out
}

define internal i64 @ed.fma.finite(i64 %x, i64 %y, i64 %z, i64 %frac, i32 %bias, i64 %sign, i64 %inf) {
entry:
  %mask = sub i64 %sign, 1
  %xa = and i64 %x, %mask
  %ya = and i64 %y, %mask
  %za = and i64 %z, %mask
  %f = trunc i64 %frac to i32
  %offset = add i32 %bias, %f
  %a = call { i128, i32 } @ed.fma.parts(i64 %xa, i64 %frac, i32 %offset)
  %b = call { i128, i32 } @ed.fma.parts(i64 %ya, i64 %frac, i32 %offset)
  %c = call { i128, i32 } @ed.fma.parts(i64 %za, i64 %frac, i32 %offset)
  %am = extractvalue { i128, i32 } %a, 0
  %bm = extractvalue { i128, i32 } %b, 0
  %cm = extractvalue { i128, i32 } %c, 0
  %ae = extractvalue { i128, i32 } %a, 1
  %be = extractvalue { i128, i32 } %b, 1
  %ce = extractvalue { i128, i32 } %c, 1
  ; A binary64 product has at most 106 significant bits.
  %p = mul i128 %am, %bm
  %pe = add i32 %ae, %be
  %plz = call i128 @llvm.ctlz.i128(i128 %p, i1 false)
  %clz = call i128 @llvm.ctlz.i128(i128 %cm, i1 false)
  %ps = sub i128 %plz, 2
  %cs = sub i128 %clz, 2
  %pn = shl i128 %p, %ps
  %cn = shl i128 %cm, %cs
  %pi = trunc i128 %ps to i32
  %ci = trunc i128 %cs to i32
  %pu = sub i32 %pe, %pi
  %cu0 = sub i32 %ce, %ci
  %zero = icmp eq i128 %cm, 0
  %cu = select i1 %zero, i32 %pu, i32 %cu0
  %larger = icmp sgt i32 %pu, %cu
  %u = select i1 %larger, i32 %pu, i32 %cu
  %pg = sub i32 %u, %pu
  %cg = sub i32 %u, %cu
  %pa = call i128 @ed.fma.align(i128 %pn, i32 %pg)
  %ca = call i128 @ed.fma.align(i128 %cn, i32 %cg)
  %xy = xor i64 %x, %y
  %pbit = and i64 %xy, %sign
  %cbit = and i64 %z, %sign
  %pneg = icmp ne i64 %pbit, 0
  %cneg = icmp ne i64 %cbit, 0
  %pm = sub i128 0, %pa
  %cc = sub i128 0, %ca
  %pv = select i1 %pneg, i128 %pm, i128 %pa
  %cv = select i1 %cneg, i128 %cc, i128 %ca
  %sum = add i128 %pv, %cv
  %exactzero = icmp eq i128 %sum, 0
  br i1 %exactzero, label %cancel, label %magnitude
cancel:
  ret i64 0
magnitude:
  %neg = icmp slt i128 %sum, 0
  %s = select i1 %neg, i64 %sign, i64 0
  %minus = sub i128 0, %sum
  %m = select i1 %neg, i128 %minus, i128 %sum
  %lz = call i128 @llvm.ctlz.i128(i128 %m, i1 false)
  %zeros = trunc i128 %lz to i32
  %top = sub i32 127, %zeros
  %power = add i32 %top, %u
  %e = add i32 %power, %bias
  %tiny = icmp slt i32 %e, 1
  %biased = select i1 %tiny, i32 1, i32 %e
  %unit = sub i32 %biased, %offset
  %bits = sub i32 %unit, %u
  %too.small = icmp sge i32 %bits, 128
  br i1 %too.small, label %underflow, label %fit
underflow:
  ret i64 %s
fit:
  %right = icmp sgt i32 %bits, 0
  br i1 %right, label %round, label %exact
exact:
  %left = sub i32 0, %bits
  %count = zext i32 %left to i128
  %full = shl i128 %m, %count
  br label %pack
round:
  %shift = zext i32 %bits to i128
  %q = lshr i128 %m, %shift
  %back = shl i128 %q, %shift
  %rem = sub i128 %m, %back
  %k = sub i128 %shift, 1
  %half = shl i128 1, %k
  %above = icmp ugt i128 %rem, %half
  %tie = icmp eq i128 %rem, %half
  %odd = trunc i128 %q to i1
  %up = and i1 %tie, %odd
  %increment = or i1 %above, %up
  %extra = zext i1 %increment to i128
  %rounded = add i128 %q, %extra
  br label %pack
pack:
  ; Add the implicit bit to exponent minus one. A carry from rounding
  ; promotes a subnormal or overflows to infinity without a second round.
  %value = phi i128 [ %full, %exact ], [ %rounded, %round ]
  %v = trunc i128 %value to i64
  %before = sub i32 %biased, 1
  %base = zext i32 %before to i64
  %exp = shl i64 %base, %frac
  %raw = add i64 %exp, %v
  %overflow = icmp uge i64 %raw, %inf
  %abs = select i1 %overflow, i64 %inf, i64 %raw
  %result = or i64 %abs, %s
  ret i64 %result
}
