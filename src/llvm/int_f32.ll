; Keep 24 significant bits and round once, with ties to even. Avoid
; compiler-rt conversion calls for wide integers in standalone images.
declare i128 @llvm.ctlz.i128(i128, i1 immarg)
define internal float @int.f32(i128 %magnitude, i1 %negative) {
  %zeros = call i128 @llvm.ctlz.i128(i128 %magnitude, i1 false)
  %wide = icmp ult i128 %zeros, 104
  %discard = sub i128 104, %zeros
  %shift = select i1 %wide, i128 %discard, i128 0
  %top = lshr i128 %magnitude, %shift
  %scaled = shl i128 %top, %shift
  %lost = sub i128 %magnitude, %scaled
  %unit = shl i128 1, %shift
  %half = lshr i128 %unit, 1
  %more = icmp ugt i128 %lost, %half
  %tie = icmp eq i128 %lost, %half
  %odd = trunc i128 %top to i1
  %tie.up = and i1 %tie, %odd
  %up = or i1 %more, %tie.up
  %round = and i1 %wide, %up
  %increment = zext i1 %round to i32
  %kept = trunc i128 %top to i32
  %rounded = add i32 %kept, %increment
  ; The rounded significand is at most 2^24, exactly representable.
  ; Adding the power-of-two scale also handles carry into infinity.
  %base = uitofp i32 %rounded to float
  %bits = bitcast float %base to i32
  %amount = trunc i128 %shift to i32
  %exponent = shl i32 %amount, 23
  %absolute = add i32 %bits, %exponent
  %sign = select i1 %negative, i32 -2147483648, i32 0
  %signed = or i32 %absolute, %sign
  %result = bitcast i32 %signed to float
  ret float %result
}
