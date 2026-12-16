//! Scalar integer intrinsics. All supported targets store integers in
//! little-endian order. Wire data never contains ABI alignment padding.
use super::*;
use crate::numeric::{Integer, Scalar};
use layout::OptionLayout;

fn resize(out: &mut String, value: &str, src: Integer, bits: u32, name: &str) {
    let op = if src.bits > bits {
        "trunc"
    } else if src.signed {
        "sext"
    } else {
        "zext"
    };
    if src.bits == bits {
        writeln!(out, "  %{name} = freeze i{bits} {value}").unwrap();
    } else {
        writeln!(out, "  %{name} = {op} i{} {value} to i{bits}", src.bits).unwrap();
    }
}

fn convert(
    out: &mut String,
    op: Scalar,
    src: Integer,
    dest: Integer,
    optional: Option<&OptionLayout>,
) {
    let bits = dest.bits;
    resize(out, "%x", src, bits, "converted");
    if op == Scalar::Wrap {
        writeln!(out, "  ret i{bits} %converted").unwrap();
        return;
    }
    // Only materialize limits that fit the input type. Compare in its
    // signedness before truncating, including for same-width sign changes.
    let (min, max) = dest.bounds();
    let (low, high) = src.bounds();
    let sign = if src.signed { "s" } else { "u" };
    let mut below = "false";
    let mut above = "false";
    if low < min {
        writeln!(out, "  %below = icmp {sign}lt i{} %x, {min}", src.bits).unwrap();
        below = "%below";
    }
    if high > max {
        writeln!(out, "  %above = icmp {sign}gt i{} %x, {max}", src.bits).unwrap();
        above = "%above";
    }
    if let Some(layout) = optional {
        writeln!(out,"  %bad = or i1 {below}, {above}\n  br i1 %bad, label %error, label %ok\nerror:\n{}\nok:\n{}",layout.failure(),layout.success_with("%converted")).unwrap();
    } else {
        writeln!(out,"  %floor = select i1 {below}, i{bits} {min}, i{bits} %converted\n  %clamp = select i1 {above}, i{bits} {max}, i{bits} %floor\n  ret i{bits} %clamp").unwrap();
    }
}

fn shift(out: &mut String, int: Integer, right: bool) {
    let bits = int.bits;
    let signed = right && int.signed;
    let inst = if !right {
        "shl"
    } else if signed {
        "ashr"
    } else {
        "lshr"
    };
    // LLVM shifts by the word width or more are poison. Clamp in usize
    // before narrowing the count, otherwise e.g. 256 becomes 0 for u8.
    writeln!(
        out,
        "  %large = icmp uge i64 %y, {bits}\n  %limit = select i1 %large, i64 {}, i64 %y",
        bits - 1
    )
    .unwrap();
    resize(out, "%limit", Integer::USIZE, bits, "count");
    writeln!(out, "  %shift = {inst} i{bits} %x, %count").unwrap();
    if signed {
        writeln!(out, "  ret i{bits} %shift").unwrap();
    } else {
        writeln!(
            out,
            "  %result = select i1 %large, i{bits} 0, i{bits} %shift\n  ret i{bits} %result"
        )
        .unwrap();
    }
}

impl Backend<'_> {
    // Avoid expanding variable shifts of thousands of bits into a target
    // specific cascade of machine-width shifts and select instructions.
    fn wide_shift(&mut self, out: &mut String, int: Integer, right: bool) {
        self.format_runtime = true;
        self.intrinsic("eidos_rt_shift", "void", "i32, i32, i64, ptr, ptr");
        let width = int.bits;
        let storage = width.next_multiple_of(8);
        resize(
            out,
            "%x",
            Integer {
                signed: false,
                ..int
            },
            storage,
            "raw",
        );
        writeln!(
            out,
            r#"  %src = alloca i{storage}
  %dst = alloca i{storage}
  store i{storage} %raw, ptr %src
  store i{storage} 0, ptr %dst
  call void @eidos_rt_shift(i32 {}, i32 {}, i64 %y, ptr %src, ptr %dst)
  %result = load i{width}, ptr %dst
  ret i{width} %result"#,
            int.runtime_bits(),
            u32::from(right)
        )
        .unwrap();
    }

    fn reverse_bytes(&mut self) {
        if self.symbols.insert("int.reverse".into()) {
            self.output.push_str(
                r#"define internal void @int.reverse(ptr noalias %out, ptr noalias %in, i64 %len) {
entry:
  br label %loop
loop:
  %i = phi i64 [0, %entry], [%next, %loop]
  %next = add i64 %i, 1
  %j = sub i64 %len, %next
  %src = getelementptr i8, ptr %in, i64 %i
  %dst = getelementptr i8, ptr %out, i64 %j
  %b = load i8, ptr %src
  store i8 %b, ptr %dst
  %done = icmp eq i64 %next, %len
  br i1 %done, label %end, label %loop
end:
  ret void
}
"#,
            );
        }
    }

    fn encode_integer(
        &mut self,
        out: &mut String,
        int: Integer,
        big: bool,
        result: &Ty,
        at: usize,
    ) -> Result<()> {
        let alloc = self.array_allocator(result, at)?;
        let bytes = int.bits.div_ceil(8);
        let bits = bytes * 8;
        writeln!(out,"  %buf = call ptr @{alloc}(i64 {bytes})\n  %len = getelementptr %header, ptr %buf, i64 1\n  %data = getelementptr i64, ptr %len, i64 1").unwrap();
        resize(
            out,
            "%x",
            Integer {
                signed: false,
                ..int
            },
            bits,
            "raw",
        );
        if big {
            self.reverse_bytes();
            writeln!(out,"  %tmp = alloca i{bits}\n  store i{bits} %raw, ptr %tmp\n  call void @int.reverse(ptr %data, ptr %tmp, i64 {bytes})").unwrap();
        } else {
            writeln!(out, "  store i{bits} %raw, ptr %data, align 1").unwrap();
        }
        out.push_str("  ret ptr %buf\n");
        Ok(())
    }

    fn decode_integer(&mut self, out: &mut String, int: Integer, big: bool, opt: &OptionLayout) {
        self.ensure_rc();
        let bytes = int.bits.div_ceil(8);
        let bits = bytes * 8;
        writeln!(out,"  %len = getelementptr %header, ptr %x, i64 1\n  %n = load i64, ptr %len, align 1\n  %size = icmp eq i64 %n, {bytes}\n  br i1 %size, label %read, label %error\nerror:\n{}\nread:\n  %data = getelementptr i64, ptr %len, i64 1",opt.failure()).unwrap();
        let data = if big {
            self.reverse_bytes();
            writeln!(out,"  %tmp = alloca i{bits}\n  call void @int.reverse(ptr %tmp, ptr %data, i64 {bytes})").unwrap();
            "%tmp"
        } else {
            "%data"
        };
        writeln!(out, "  %raw = load i{bits}, ptr {data}, align 1").unwrap();
        if bits != int.bits {
            writeln!(out,"  %extra = lshr i{bits} %raw, {}\n  %fits = icmp eq i{bits} %extra, 0\n  br i1 %fits, label %valid, label %error\nvalid:",int.bits).unwrap();
        }
        resize(
            out,
            "%raw",
            Integer {
                bits,
                signed: false,
            },
            int.bits,
            "value",
        );
        writeln!(out, "{}", opt.success()).unwrap();
    }

    fn parse_integer(
        &mut self,
        out: &mut String,
        int: Integer,
        result: &Ty,
        at: usize,
    ) -> Result<()> {
        self.ensure_rc();
        self.format_runtime = true;
        self.intrinsic("eidos_rt_parse_integer", "i32", "i32, ptr, i64, ptr, ptr");
        let error = result.parts().1[0];
        let repr = layout::ty(self.world, result, at)?;
        let err_repr = layout::ty(self.world, error, at)?;
        let ok = layout::tag_index(self.world, result, "Ok", at)?;
        let err = layout::tag_index(self.world, result, "Err", at)?;
        let bits = int.bits;
        let storage = bits.next_multiple_of(8);
        writeln!(out,r#"  %len = getelementptr %header, ptr %x, i64 1
  %n = load i64, ptr %len, align 1
  %data = getelementptr i64, ptr %len, i64 1
  %raw = alloca i{storage}
  %index = alloca i64, align 8
  store i{storage} 0, ptr %raw
  %code = call i32 @eidos_rt_parse_integer(i32 {}, ptr %data, i64 %n, ptr %raw, ptr %index)
  %offset = load i64, ptr %index, align 8
  %error = insertvalue {repr} zeroinitializer, i32 {err}, 0
  switch i32 %code, label %bad4 [i32 0, label %ok i32 1, label %bad1 i32 2, label %bad2 i32 3, label %bad3]
ok:
  %value = load i{bits}, ptr %raw
  %tag = insertvalue {repr} zeroinitializer, i32 {ok}, 0
  %success = insertvalue {repr} %tag, i{bits} %value, {}, 0
  ret {repr} %success"#, int.runtime_bits(),ok+1).unwrap();
        for (code, name, position) in [
            (1, "Int.EmptyInput", false),
            (2, "Int.InvalidDigit", true),
            (3, "Int.Overflow", true),
            (4, "Int.NegativeUnsigned", false),
        ] {
            let tag = layout::tag_index(self.world, error, name, at)?;
            writeln!(
                out,
                "bad{code}:\n  %kind{code} = insertvalue {err_repr} zeroinitializer, i32 {tag}, 0"
            )
            .unwrap();
            let reason = if position {
                writeln!(
                    out,
                    "  %pos{code} = insertvalue {err_repr} %kind{code}, i64 %offset, {}, 0",
                    tag + 1
                )
                .unwrap();
                "pos"
            } else {
                "kind"
            };
            writeln!(out,"  %fail{code} = insertvalue {repr} %error, {err_repr} %{reason}{code}, {}, 0\n  ret {repr} %fail{code}",err+1).unwrap();
        }
        Ok(())
    }

    pub(super) fn scalar(
        &mut self,
        op: Scalar,
        args: &[&Ty],
        result: &Ty,
        at: usize,
    ) -> Result<String> {
        use Scalar::*;
        let key = format!(
            "int.{op:?}.{}.{}",
            self.memory_id(args[0]),
            self.memory_id(result)
        );
        if !self.symbols.insert(key.clone()) {
            return Ok(key);
        }
        let ty = layout::ty(self.world, args[0], at)?;
        let repr = layout::ty(self.world, result, at)?;
        let second = if args.len() == 2 {
            format!(", {} %y", layout::ty(self.world, args[1], at)?)
        } else {
            String::new()
        };
        let mut body = format!("define internal {repr} @{key}({ty} %x{second}) {{\n");
        let domain = |ty: &Ty| {
            Integer::of(ty)
                .ok_or_else(|| unsupported(at, format!("expected scalar integer, found {ty}")))
        };
        let target = || domain(op.result(result));
        let option = op
            .optional()
            .then(|| OptionLayout::new(self.world, result, at))
            .transpose()?;
        match op {
            Parse => self.parse_integer(&mut body, target()?, result, at)?,
            Min | Max => {
                let (low, high) = target()?.bounds();
                writeln!(body, "  ret {repr} {}", if op == Min { low } else { high }).unwrap();
            }
            Width => writeln!(body, "  ret i64 {}", domain(args[0])?.bits).unwrap(),
            And | Or | Xor | Not => {
                let inst = if op == And {
                    "and"
                } else if op == Or {
                    "or"
                } else {
                    "xor"
                };
                let rhs = if op == Not { "-1" } else { "%y" };
                writeln!(
                    body,
                    "  %result = {inst} {ty} %x, {rhs}\n  ret {repr} %result"
                )
                .unwrap();
            }
            Shl | Shr => {
                let int = domain(args[0])?;
                if int.bits > 128 {
                    self.wide_shift(&mut body, int, op == Shr);
                } else {
                    shift(&mut body, int, op == Shr);
                }
            }
            Checked | Wrap | Saturate => {
                convert(&mut body, op, domain(args[0])?, target()?, option.as_ref())
            }
            ToLe | ToBe => {
                self.encode_integer(&mut body, domain(args[0])?, op == ToBe, result, at)?
            }
            FromLe | FromBe => {
                self.decode_integer(&mut body, target()?, op == FromBe, option.as_ref().unwrap())
            }
        }
        body.push_str("}\n");
        self.output.push_str(&body);
        Ok(key)
    }
}
