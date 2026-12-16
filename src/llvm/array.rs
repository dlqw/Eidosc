//! Managed arrays store the length after the reference-counted header.
//! The element area follows it. Zero-sized elements still carry a length.
use super::*;
mod list;
mod transform;
pub(super) use transform::Transform;

pub(super) const RANGE_LENGTH: &str = r#"  %a = sext i32 %lo to i64
  %b = sext i32 %hi to i64
  %distance = sub i64 %b, %a
  %empty = icmp slt i64 %distance, 0
  %n = select i1 %empty, i64 0, i64 %distance
"#;
pub(super) const RANGE_VALUE: &str = r#"  %delta = trunc i64 %i to i32
  %value = add i32 %lo, %delta
"#;

pub(super) fn element(t: &Ty, at: usize) -> Result<&Ty> {
    match t.parts().1.as_slice() {
        [x] if t.root() == "Array" => Ok(*x),
        _ => Err(unsupported(at, format!("expected array, found {t}"))),
    }
}
/// A borrowed input stays live through the callback. Only a unique
/// source needs to relinquish that reference afterwards. A consuming
/// callback gets a copy only if another owner still needs the element.
struct Item {
    before: String,
    after: String,
}
impl Item {
    fn transfer(b: &mut Backend<'_>, ty: &Ty, borrowed: bool, at: usize) -> Result<Self> {
        let mut before = String::new();
        let mut after = String::new();
        if borrowed {
            b.reference(&mut after, ty, "%value", false, at)?;
        } else {
            b.reference(&mut before, ty, "%value", true, at)?;
        }
        Ok(Self {
            before: conditional(&before, false, "copy.item"),
            after: conditional(&after, true, "drop.item"),
        })
    }
}

fn conditional(code: &str, unique: bool, label: &str) -> String {
    if code.is_empty() {
        return String::new();
    }
    let (yes, no) = if unique {
        ("run", "end")
    } else {
        ("end", "run")
    };
    format!(
        "  br i1 %unique, label %{label}.{yes}, label %{label}.{no}\n{label}.run:\n{code}  br label %{label}.end\n{label}.end:\n"
    )
}

impl Backend<'_> {
    pub(super) fn array_allocator(&mut self, t: &Ty, at: usize) -> Result<String> {
        self.ensure_rc();
        let item = element(t, at)?;
        let repr = layout::ty(self.world, item, at)?;
        let id = self.memory_id(t);
        let key = format!("array.new.{id}");
        if !self.symbols.insert(key.clone()) {
            return Ok(key);
        }
        let mut release = String::new();
        memory::array_edges(self.world, item, &mut release, at)?;
        writeln!(
            self.output,
            "define internal ptr @array.destroy.{id}(ptr %cell, ptr %rest, ptr %visit) {{\n{release}}}"
        )
        .unwrap();
        writeln!(
            self.output,
            r#"define internal ptr @{key}(i64 %n) {{
  %stride = ptrtoint ptr getelementptr ({repr}, ptr null, i64 1) to i64
  %size = call i64 @array.size(i64 %n, i64 %stride)
  %cell = call ptr @rc.allocate(ptr null, i64 %size, ptr @array.destroy.{id})
  %cap = getelementptr %header, ptr %cell, i32 0, i32 1
  store i64 %n, ptr %cap
  %length = getelementptr %header, ptr %cell, i64 1
  store i64 %n, ptr %length, align 1
  ret ptr %cell
}}"#
        )
        .unwrap();
        Ok(key)
    }
    pub(super) fn print_array(&mut self, key: &str, t: &Ty, at: usize) -> Result<()> {
        let item = element(t, at)?;
        let repr = layout::ty(self.world, item, at)?;
        let print = self.display(item, at)?;
        writeln!(
            self.output,
            r#"define internal void @{key}(ptr %sink, ptr %cell) {{
entry:
  call void @write.byte(ptr %sink, i32 91)
  %len = getelementptr %header, ptr %cell, i64 1
  %n = load i64, ptr %len, align 1
  %data = getelementptr i64, ptr %len, i64 1
  br label %test
test:
  %i = phi i64 [ 0, %entry ], [ %next, %write ]
  %end = icmp eq i64 %i, %n
  br i1 %end, label %done, label %separator
separator:
  %first = icmp eq i64 %i, 0
  br i1 %first, label %write, label %comma
comma:
  call void @write.byte(ptr %sink, i32 44)
  call void @write.byte(ptr %sink, i32 32)
  br label %write
write:
  %addr = getelementptr {repr}, ptr %data, i64 %i
  %value = load {repr}, ptr %addr, align 1
  call void @{print}(ptr %sink, {repr} %value)
  %next = add i64 %i, 1
  br label %test
done:
  call void @write.byte(ptr %sink, i32 93)
  ret void
}}"#
        )
        .unwrap();
        Ok(())
    }
    pub(super) fn fold_range(
        &mut self,
        sig: &Ty,
        at: usize,
        callback: Option<&callback::Callback>,
    ) -> Result<String> {
        let indirect = callback::Callback::indirect();
        let cb = callback.unwrap_or(&indirect);
        let callback::Callback {
            repr,
            setup,
            retain,
            release,
            ..
        } = cb;
        let (_, out) = sig.split(4);
        let a = layout::ty(self.world, &out, at)?;
        let name = cb.check(self, &[&a, "i32"], &a, at)?;
        let key = format!("range.fold.{}{name}", self.memory_id(sig));
        if !self.symbols.insert(key.clone()) {
            return Ok(key);
        }
        if callback.is_none() {
            self.ensure_rc();
        }
        let step = cb.fold_step(&a, "i32");
        // A signed half-open interval stops before incrementing INT_MAX.
        writeln!(
            self.output,
            r#"define internal {a} @{key}({repr} %f, {a} %init, i32 %lo, i32 %hi) {{
entry:
{setup}  br label %test
test:
  %value = phi i32 [ %lo, %entry ], [ %next, %step ]
  %acc = phi {a} [ %init, %entry ], [ %result, %step ]
  %more = icmp slt i32 %value, %hi
  br i1 %more, label %step, label %done
step:
{retain}{step}
  %next = add nsw i32 %value, 1
  br label %test
done:
{release}  ret {a} %acc
}}"#
        )
        .unwrap();
        Ok(key)
    }

    pub(super) fn fold(
        &mut self,
        sig: &Ty,
        at: usize,
        cb: Option<&callback::Callback>,
    ) -> Result<String> {
        let dynamic = callback::Callback::indirect();
        let cb = cb.unwrap_or(&dynamic);
        let callback::Callback {
            repr,
            setup,
            retain: duplicate,
            release,
            ..
        } = cb;
        let (args, out) = sig.split(3);
        let item = element(&args[2], at)?;
        let a = layout::ty(self.world, &out, at)?;
        let b = layout::ty(self.world, item, at)?;
        let name = cb.check(self, &[&a, &b], &a, at)?;
        let key = format!("array.fold.{}{name}", self.memory_id(sig));
        if !self.symbols.insert(key.clone()) {
            return Ok(key);
        }
        self.ensure_rc();
        let step = cb.fold_step(&a, &b);
        let Item { before, after } = Item::transfer(self, item, cb.borrows_item, at)?;
        writeln!(
            self.output,
            r#"define internal {a} @{key}({repr} %f, {a} %init, ptr %xs) {{
entry:
{setup}  %len = getelementptr %header, ptr %xs, i64 1
  %n = load i64, ptr %len, align 1
  %data = getelementptr i64, ptr %len, i64 1
  %rc = call i64 @rc.count(ptr %xs)
  %unique = icmp eq i64 %rc, 1
  br label %test
test:
  %i = phi i64 [ 0, %entry ], [ %next, %step ]
  %acc = phi {a} [ %init, %entry ], [ %result, %step ]
  %end = icmp eq i64 %i, %n
  br i1 %end, label %done, label %read
read:
  %addr = getelementptr {b}, ptr %data, i64 %i
  %value = load {b}, ptr %addr, align 1
{before}{duplicate}{step}
{after}  br label %step
step:
  %next = add i64 %i, 1
  br label %test
done:
  call void @array.consumed(ptr %xs, i1 %unique)
{release}  ret {a} %acc
}}"#
        )
        .unwrap();
        Ok(key)
    }
}
impl emit::Function<'_> {
    pub(super) fn array(&mut self, b: &mut Backend<'_>, i: &Instruction) -> Result<()> {
        let d = i.dst;
        let key = b.array_allocator(&self.types[d], i.at)?;
        let count = i.args.len();
        writeln!(self.code,"  %r{d} = call ptr @{key}(i64 {count})\n  %len{d} = getelementptr %header, ptr %r{d}, i64 1\n  %data{d} = getelementptr i64, ptr %len{d}, i64 1").unwrap();
        for (k, v) in i.args.iter().enumerate() {
            let r = v.reg();
            let t = &self.repr[r];
            writeln!(self.code,"  %element{d}.{k} = getelementptr {t}, ptr %data{d}, i64 {k}\n  store {t} %r{r}, ptr %element{d}.{k}, align 1").unwrap();
        }
        Ok(())
    }
}
