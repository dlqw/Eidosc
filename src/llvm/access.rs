use super::*;
use array::{RANGE_LENGTH, RANGE_VALUE, element};

/// Detach only from a local owner on its last read. A subsequent
/// consuming overwrite must restore the slot before the array escapes.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Read {
    Plain,
    Borrow,
    Retain,
    Transfer,
}

impl Read {
    pub fn select(fun: &emit::Function<'_>, i: &Instruction) -> Self {
        if !i.op.reads_element() || !fun.repr[i.dst].contains("ptr") {
            return Self::Plain;
        }
        if i.unused || fun.borrowed.contains(&i.dst) {
            return Self::Borrow;
        }
        let array = i.args[0];
        if !fun.borrowed.contains(&array.reg())
            && (matches!(array, Operand::Take(_)) || fun.transfers.overwritten.contains(&i.dst))
        {
            Self::Transfer
        } else {
            Self::Retain
        }
    }

    fn suffix(self) -> &'static str {
        match self {
            Self::Plain => "",
            Self::Borrow => ".borrow",
            Self::Retain => ".retain",
            Self::Transfer => ".transfer",
        }
    }

    fn acquire(self, b: &mut Backend<'_>, item: &Ty, repr: &str, at: usize) -> Result<String> {
        if matches!(self, Self::Plain | Self::Borrow) {
            return Ok(String::new());
        }
        let mut retain = String::new();
        b.reference(&mut retain, item, "%value", true, at)?;
        if self == Self::Retain {
            return Ok(retain);
        }
        // Published objects never have the positive local count 1.
        // The destructor will visit the remaining elements normally.
        Ok(format!(
            r#"  %refs = call i64 @rc.count(ptr %xs)
  %only = icmp eq i64 %refs, 1
  br i1 %only, label %move, label %copy
move:
  store {repr} zeroinitializer, ptr %addr, align 1
  br label %ready
copy:
{retain}  br label %ready
ready:
"#
        ))
    }
}

impl Backend<'_> {
    pub(super) fn access(&mut self, name: &str, sig: &Ty, mode: Read, at: usize) -> Result<String> {
        let (params, out) = sig.split(2);
        self.ensure_rc();
        let key = format!("array.{name}{}.{}", mode.suffix(), self.memory_id(sig));
        if self.symbols.contains(&key) {
            return Ok(key);
        }
        match name {
            "get" | "load" | "atIndex" => {
                self.checked_read(&key, &params, &out, name == "load", mode, at)?
            }
            "lanes" => self.lanes(&key, &params[0], &out, at)?,
            "range" => self.range(&key, &out, at)?,
            "len" | "size" => {
                let repr = layout::ty(self.world, &out, at)?;
                let size = if name == "len" {
                    "  %count = trunc i64 %n to i32\n"
                } else {
                    ""
                };
                let value = if name == "len" { "%count" } else { "%n" };
                writeln!(
                    self.output,
                    r#"define internal {repr} @{key}(ptr %xs) {{
  %len = getelementptr %header, ptr %xs, i64 1
  %n = load i64, ptr %len, align 1
{size}  ret {repr} {value}
}}"#
                )
                .unwrap()
            }
            _ => return Err(unsupported(at, name)),
        }
        self.symbols.insert(key.clone());
        Ok(key)
    }
    fn checked_read(
        &mut self,
        key: &str,
        params: &[Ty],
        out: &Ty,
        vector: bool,
        mode: Read,
        at: usize,
    ) -> Result<()> {
        let item = element(&params[0], at)?;
        let repr = layout::ty(self.world, item, at)?;
        let result = layout::ty(self.world, out, at)?;
        let payload = out.parts().1[0];
        let data = layout::ty(self.world, payload, at)?;
        let wide_index = params[1].root() == "usize";
        let width = if vector {
            payload.parts().1[1].root()
        } else {
            "1"
        };
        let index = if wide_index {
            "i64 %start"
        } else {
            "i32 %index"
        };
        let wide = if wide_index {
            ""
        } else {
            "  %start = sext i32 %index to i64\n"
        };
        let load = if vector && repr == "i1" {
            format!(
                "  %bytes = load <{width} x i8>, ptr %addr, align 1\n  %value = trunc <{width} x i8> %bytes to {data}\n"
            )
        } else {
            format!("  %value = load {data}, ptr %addr, align 1\n")
        };
        let acquire = mode.acquire(self, payload, &data, at)?;
        let source = if mode == Read::Transfer {
            "ready"
        } else {
            "read"
        };
        let tag = layout::tag_index(self.world, out, "Some", at)?;
        let field = tag + 1;
        let missing = layout::tag_index(self.world, out, "None", at)?;
        writeln!(
            self.output,
            r#"define internal {result} @{key}(ptr %xs, {index}) {{
entry:
{wide}  %len = getelementptr %header, ptr %xs, i64 1
  %n = load i64, ptr %len, align 1
  %enough = icmp uge i64 %n, {width}
  %last = sub i64 %n, {width}
  %fits = icmp ule i64 %start, %last
  %valid = and i1 %enough, %fits
  %none = insertvalue {result} zeroinitializer, i32 {missing}, 0
  br i1 %valid, label %read, label %done
read:
  %base = getelementptr i64, ptr %len, i64 1
  %addr = getelementptr {repr}, ptr %base, i64 %start
{load}{acquire}  %tagged = insertvalue {result} zeroinitializer, i32 {tag}, 0
  %some = insertvalue {result} %tagged, {data} %value, {field}, 0
  br label %done
done:
  %answer = phi {result} [ %none, %entry ], [ %some, %{source} ]
  ret {result} %answer
}}"#
        )
        .unwrap();
        Ok(())
    }
    fn lanes(&mut self, key: &str, v: &Ty, out: &Ty, at: usize) -> Result<()> {
        let vector = layout::ty(self.world, v, at)?;
        let width = v.parts().1[1].root();
        let alloc = self.array_allocator(out, at)?;
        let store = if element(out, at)?.root() == "bool" {
            format!(
                "  %bytes = zext {vector} %v to <{width} x i8>\n  store <{width} x i8> %bytes, ptr %base, align 1"
            )
        } else {
            format!("  store {vector} %v, ptr %base, align 1")
        };
        writeln!(
            self.output,
            r#"define internal ptr @{key}({vector} %v) {{
  %xs = call ptr @{alloc}(i64 {width})
  %len = getelementptr %header, ptr %xs, i64 1
  %base = getelementptr i64, ptr %len, i64 1
{store}
  ret ptr %xs
}}"#
        )
        .unwrap();
        Ok(())
    }
    fn range(&mut self, key: &str, out: &Ty, at: usize) -> Result<()> {
        let alloc = self.array_allocator(out, at)?;
        writeln!(
            self.output,
            r#"define internal ptr @{key}(i32 %lo, i32 %hi) {{
entry:
{RANGE_LENGTH}  %xs = call ptr @{alloc}(i64 %n)
  %len = getelementptr %header, ptr %xs, i64 1
  %base = getelementptr i64, ptr %len, i64 1
  br label %test
test:
  %i = phi i64 [ 0, %entry ], [ %next, %write ]
  %end = icmp eq i64 %i, %n
  br i1 %end, label %done, label %write
write:
{RANGE_VALUE}  %addr = getelementptr i32, ptr %base, i64 %i
  store i32 %value, ptr %addr, align 1
  %next = add i64 %i, 1
  br label %test
done:
  ret ptr %xs
}}"#
        )
        .unwrap();
        Ok(())
    }
}
