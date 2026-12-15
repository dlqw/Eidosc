//! Mapping and filtering share traversal and ownership rules. A range
//! supplies integers directly, so it has no source allocation to release.
use super::*;

pub(in crate::llvm) enum Transform {
    Map,
    Filter,
    MapRange,
    FilterRange,
}

struct Input {
    parameters: &'static str,
    open: String,
    read: String,
    close: &'static str,
}

impl Input {
    const ARRAY_HEADER: &str = r#"  %len = getelementptr %header, ptr %xs, i64 1
  %n = load i64, ptr %len, align 1
  %data = getelementptr i64, ptr %len, i64 1
  %rc = call i64 @rc.count(ptr %xs)
  %unique = icmp eq i64 %rc, 1
"#;

    // With a single destination phi, LLVM versions the loop on the distance
    // between input and output. Equal addresses then take the scalar fallback.
    // Give the optimizer a loop with one address for both load and store.
    fn numeric_map(a: &str, alloc: &str, prefix: &str) -> Self {
        Self {
            parameters: "ptr %xs",
            open: format!(
                r#"{}  br i1 %unique, label %inplace.test, label %start
inplace.test:
  %index = phi i64 [ 0, %entry ], [ %inc, %inplace.body ]
  %complete = icmp eq i64 %index, %n
  br i1 %complete, label %inplace.done, label %inplace.body
inplace.body:
  %slot = getelementptr {a}, ptr %data, i64 %index
  %item = load {a}, ptr %slot, align 1
  %updated = call {a} {prefix}{a} %item)
  store {a} %updated, ptr %slot, align 1
  %inc = add i64 %index, 1
  br label %inplace.test
inplace.done:
  ret ptr %xs
start:
  %result = call ptr @{alloc}(i64 %n)
"#,
                Self::ARRAY_HEADER
            ),
            read: Self::read_element(a),
            close: "  call void @array.consumed(ptr %xs, i1 false)\n",
        }
    }

    fn read_element(a: &str) -> String {
        format!(
            "  %addr = getelementptr {a}, ptr %data, i64 %i\n  %value = load {a}, ptr %addr, align 1\n"
        )
    }

    fn array(a: &str, alloc: &str, reuse: bool) -> Self {
        Self {
            parameters: "ptr %xs",
            open: format!(
                r#"{}  %inplace = and i1 %unique, {reuse}
  br i1 %inplace, label %start, label %copy
copy:
  %new = call ptr @{alloc}(i64 %n)
  br label %start
start:
  %result = phi ptr [ %xs, %entry ], [ %new, %copy ]
"#,
                Self::ARRAY_HEADER
            ),
            read: Self::read_element(a),
            close: r#"  br i1 %inplace, label %finish, label %consume
consume:
  call void @array.consumed(ptr %xs, i1 %unique)
  br label %finish
finish:
"#,
        }
    }
    fn range(alloc: &str) -> Self {
        Self {
            parameters: "i32 %lo, i32 %hi",
            open: format!(
                "{RANGE_LENGTH}  br label %start\nstart:\n  %result = call ptr @{alloc}(i64 %n)\n"
            ),
            read: RANGE_VALUE.into(),
            close: "",
        }
    }
}

impl Backend<'_> {
    pub(in crate::llvm) fn array_map(&mut self, sig: &Ty, at: usize) -> Result<String> {
        self.transform(sig, at, Transform::Map, None)
    }
    pub(in crate::llvm) fn transform(
        &mut self,
        sig: &Ty,
        at: usize,
        kind: Transform,
        cb: Option<&callback::Callback>,
    ) -> Result<String> {
        let dynamic = callback::Callback::indirect();
        let cb = cb.unwrap_or(&dynamic);
        let callback::Callback {
            repr,
            setup,
            retain: duplicate,
            release,
            prefix,
            ..
        } = cb;
        let filter = matches!(kind, Transform::Filter | Transform::FilterRange);
        let range = matches!(kind, Transform::MapRange | Transform::FilterRange);
        let (args, out) = sig.split(if range { 3 } else { 2 });
        let source = &args[1];
        let input = if range { source } else { element(source, at)? };
        let a = layout::ty(self.world, input, at)?;
        let z = layout::ty(self.world, element(&out, at)?, at)?;
        let name = cb.check(self, &[&a], if filter { "i1" } else { &z }, at)?;
        let alloc = self.array_allocator(&out, at)?;
        let op = if filter { "filter" } else { "map" };
        let origin = if range { "range" } else { "array" };
        let key = format!("{origin}.{op}.{}{name}", self.memory_id(sig));
        if !self.symbols.insert(key.clone()) {
            return Ok(key);
        }
        let (before, step) = if filter {
            (String::new(), self.filter_step(input, &a, cb, at)?)
        } else {
            let Item { before, after } = Item::transfer(self, input, cb.borrows_item, at)?;
            (
                before,
                format!(
                    r#"  %mapped = call {z} {prefix}{a} %value)
{after}  %dest = getelementptr {z}, ptr %target, i64 %i
  store {z} %mapped, ptr %dest, align 1
  br label %advance
advance:
  %count = add i64 %used, 1"#
                ),
            )
        };
        let Input {
            parameters,
            open,
            read,
            close,
        } = if range {
            Input::range(&alloc)
        } else if !filter
            && source == &out
            && (matches!(input.root(), "f32" | "f64")
                || crate::numeric::Integer::of(input).is_some())
            && duplicate.is_empty()
            && release.is_empty()
        {
            Input::numeric_map(&a, &alloc, prefix)
        } else {
            Input::array(&a, &alloc, source == &out)
        };
        writeln!(
            self.output,
            r#"define internal ptr @{key}({repr} %f, {parameters}) {{
entry:
{setup}{open}  %size = getelementptr %header, ptr %result, i64 1
  %target = getelementptr i64, ptr %size, i64 1
  br label %test
test:
  %i = phi i64 [ 0, %start ], [ %next, %advance ]
  %used = phi i64 [ 0, %start ], [ %count, %advance ]
  %end = icmp eq i64 %i, %n
  br i1 %end, label %done, label %read
read:
{read}{before}{duplicate}{step}
  %next = add i64 %i, 1
  br label %test
done:
  store i64 %used, ptr %size, align 1
{close}{release}  ret ptr %result
}}"#
        )
        .unwrap();
        Ok(key)
    }
    // Filtering keeps the original live until the predicate decides.
    // Shared inputs need a result reference only for accepted elements.
    fn filter_step(
        &mut self,
        item: &Ty,
        a: &str,
        cb: &callback::Callback,
        at: usize,
    ) -> Result<String> {
        let mut retain = String::new();
        let mut release = String::new();
        self.reference(&mut retain, item, "%value", true, at)?;
        self.reference(&mut release, item, "%value", false, at)?;
        let predicate = if cb.borrows_item { "" } else { &retain };
        let drop = conditional(&release, true, "rejected");
        let copy = conditional(&retain, false, "accepted");
        let prefix = &cb.prefix;
        Ok(format!(
            r#"{predicate}  %keep = call i1 {prefix}{a} %value)
  br i1 %keep, label %accept, label %reject
reject:
{drop}  br label %discard
discard:
  br label %advance
accept:
{copy}  br label %write
write:
  %dest = getelementptr {a}, ptr %target, i64 %used
  store {a} %value, ptr %dest, align 1
  %more = add i64 %used, 1
  br label %advance
advance:
  %count = phi i64 [ %more, %write ], [ %used, %discard ]"#
        ))
    }
}
