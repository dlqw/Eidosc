; Scalar entry points for targets without a hosted math library.
declare i128 @llvm.ctlz.i128(i128, i1 immarg)
define internal float @ed.frem.float(float %x, float %y) {
entry:
  %neg = fcmp olt float %x, 0.0
  %minus.x = fneg float %x
  %a = select i1 %neg, float %minus.x, float %x
  %neg.y = fcmp olt float %y, 0.0
  %minus.y = fneg float %y
  %b = select i1 %neg.y, float %minus.y, float %y
  %bad.x = fcmp uge float %a, 0x7FF0000000000000
  %bad.y = fcmp ueq float %b, 0.0
  %bad = or i1 %bad.x, %bad.y
  br i1 %bad, label %invalid, label %compare
invalid:
  ret float 0x7FF8000000000000
compare:
  %small = fcmp olt float %a, %b
  br i1 %small, label %original, label %grow
original:
  ret float %x
grow:
  %unit = phi float [ %b, %compare ], [ %double, %larger ]
  %room = fsub float %a, %unit
  %fits = fcmp oge float %room, %unit
  br i1 %fits, label %larger, label %reduce
larger:
  %double = fadd float %unit, %unit
  br label %grow
reduce:
  %left = phi float [ %a, %grow ], [ %rest, %smaller ]
  %part = phi float [ %unit, %grow ], [ %half, %smaller ]
  %enough = fcmp oge float %left, %part
  %diff = fsub float %left, %part
  %rest = select i1 %enough, float %diff, float %left
  %last = fcmp oeq float %part, %b
  br i1 %last, label %exit, label %smaller
smaller:
  %half = fmul float %part, 0.5
  br label %reduce
exit:
  %minus = fneg float %rest
  %result = select i1 %neg, float %minus, float %rest
  ret float %result
}
define internal double @ed.frem.double(double %x, double %y) {
entry:
  %neg = fcmp olt double %x, 0.0
  %minus.x = fneg double %x
  %a = select i1 %neg, double %minus.x, double %x
  %neg.y = fcmp olt double %y, 0.0
  %minus.y = fneg double %y
  %b = select i1 %neg.y, double %minus.y, double %y
  %bad.x = fcmp uge double %a, 0x7FF0000000000000
  %bad.y = fcmp ueq double %b, 0.0
  %bad = or i1 %bad.x, %bad.y
  br i1 %bad, label %invalid, label %compare
invalid:
  ret double 0x7FF8000000000000
compare:
  %small = fcmp olt double %a, %b
  br i1 %small, label %original, label %grow
original:
  ret double %x
grow:
  %unit = phi double [ %b, %compare ], [ %double, %larger ]
  %room = fsub double %a, %unit
  %fits = fcmp oge double %room, %unit
  br i1 %fits, label %larger, label %reduce
larger:
  %double = fadd double %unit, %unit
  br label %grow
reduce:
  %left = phi double [ %a, %grow ], [ %rest, %smaller ]
  %part = phi double [ %unit, %grow ], [ %half, %smaller ]
  %enough = fcmp oge double %left, %part
  %diff = fsub double %left, %part
  %rest = select i1 %enough, double %diff, double %left
  %last = fcmp oeq double %part, %b
  br i1 %last, label %exit, label %smaller
smaller:
  %half = fmul double %part, 0.5
  br label %reduce
exit:
  %minus = fneg double %rest
  %result = select i1 %neg, double %minus, double %rest
  ret double %result
}
define internal float @ed.fma.float(float %x, float %y, float %z) {
entry:
  %x32 = bitcast float %x to i32
  %x64 = zext i32 %x32 to i64
  %xa = and i64 %x64, 2147483647
  %xspecial = icmp uge i64 %xa, 2139095040
  %y32 = bitcast float %y to i32
  %y64 = zext i32 %y32 to i64
  %ya = and i64 %y64, 2147483647
  %yspecial = icmp uge i64 %ya, 2139095040
  %z32 = bitcast float %z to i32
  %z64 = zext i32 %z32 to i64
  %za = and i64 %z64, 2147483647
  %zspecial = icmp uge i64 %za, 2139095040
  %zx = icmp eq i64 %xa, 0
  %zy = icmp eq i64 %ya, 0
  %zero = or i1 %zx, %zy
  %special = or i1 %xspecial, %yspecial
  %simple = or i1 %zero, %special
  br i1 %simple, label %ordinary, label %addend
ordinary:
  %p = fmul float %x, %y
  %v = fadd float %p, %z
  ret float %v
addend:
  br i1 %zspecial, label %nonfinite, label %compute
nonfinite:
  %quiet = fadd float %z, 0.0
  ret float %quiet
compute:
  %raw = call i64 @ed.fma.finite(i64 %x64, i64 %y64, i64 %z64, i64 23, i32 127, i64 2147483648, i64 2139095040)
  %word = trunc i64 %raw to i32
  %r = bitcast i32 %word to float
  ret float %r
}
define internal double @ed.fma.double(double %x, double %y, double %z) {
entry:
  %x64 = bitcast double %x to i64
  %xa = and i64 %x64, 9223372036854775807
  %xspecial = icmp uge i64 %xa, 9218868437227405312
  %y64 = bitcast double %y to i64
  %ya = and i64 %y64, 9223372036854775807
  %yspecial = icmp uge i64 %ya, 9218868437227405312
  %z64 = bitcast double %z to i64
  %za = and i64 %z64, 9223372036854775807
  %zspecial = icmp uge i64 %za, 9218868437227405312
  %zx = icmp eq i64 %xa, 0
  %zy = icmp eq i64 %ya, 0
  %zero = or i1 %zx, %zy
  %special = or i1 %xspecial, %yspecial
  %simple = or i1 %zero, %special
  br i1 %simple, label %ordinary, label %addend
ordinary:
  %p = fmul double %x, %y
  %v = fadd double %p, %z
  ret double %v
addend:
  br i1 %zspecial, label %nonfinite, label %compute
nonfinite:
  %quiet = fadd double %z, 0.0
  ret double %quiet
compute:
  %raw = call i64 @ed.fma.finite(i64 %x64, i64 %y64, i64 %z64, i64 52, i32 1023, i64 9223372036854775808, i64 9218868437227405312)
  %r = bitcast i64 %raw to double
  ret double %r
}
