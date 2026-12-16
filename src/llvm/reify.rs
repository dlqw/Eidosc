//! Instantiate a pure value from the already evaluated source. A converter
//! can transfer an owned inline product if each live edge maps one-to-one.
//! Otherwise it borrows the source until the destination is initialized.
//! Heap recursion is cut at nominal nodes by an intrusive list of unfinished
//! destinations. No pending node can escape the outer call.
use super::*;

/// Changing the type of an inactive field does not change any live edge.
/// Heap conversions and adapter projections may add or discard edges.
fn transferable(w: &LayoutContext<'_>, from: &Ty, to: &Ty, at: usize) -> Result<bool> {
    let mut work = vec![(from.clone(), to.clone())];
    let mut seen = Set::new();
    while let Some((x, y)) = work.pop() {
        if x == y || x.root() == "#empty" || !seen.insert((x.clone(), y.clone())) {
            continue;
        }
        if let (Ty::Tuple(a), Ty::Tuple(z)) = (&x, &y) {
            if a.len() != z.len() {
                return Ok(false);
            }
            work.extend(a.iter().cloned().zip(z.iter().cloned()));
        } else if x.root() != y.root() || memory::managed(w, &x) {
            return Ok(false);
        } else if matches!(x.root(), "Graph" | "NodeId") {
            work.push((layout::storage(w, &x, at)?, layout::storage(w, &y, at)?));
        } else if w.data.contains_key(x.root()) {
            let a = layout::variants(w, &x, at)?;
            let z = layout::variants(w, &y, at)?;
            for ((_, xs), (_, ys)) in a.into_iter().zip(z) {
                work.extend(xs.into_iter().zip(ys));
            }
        } else {
            return Ok(false);
        }
    }
    Ok(true)
}

impl emit::Function<'_> {
    pub(super) fn instantiate_data(
        &mut self,
        b: &mut Backend<'_>,
        i: &Instruction,
    ) -> Result<String> {
        let r = i.args[0].reg();
        let to = &self.types[i.dst];
        let take = matches!(i.args[0], Operand::Take(_))
            && !self.borrowed.contains(&r)
            && transferable(b.world, &self.types[r], to, i.at)?;
        if take {
            self.transfers.instances.insert(i.dst);
            if self.types[r] == *to {
                return Ok(format!("freeze {} %r{r}", self.repr[r]));
            }
        }
        self.reify(b, i, to, take)
    }

    pub(super) fn quantify(&mut self, b: &mut Backend<'_>, i: &Instruction) -> Result<String> {
        let d = i.dst;
        let out = &self.repr[d];
        let mut value = "zeroinitializer".to_owned();
        for (k, t) in self.adapters.slots[&d].iter().enumerate() {
            let call = self.reify(b, i, t, false)?;
            let repr = layout::ty(b.world, t, i.at)?;
            writeln!(self.code,"  %q{d}.item{k} = {call}\n  %q{d}.table{k} = insertvalue {out} {value}, {repr} %q{d}.item{k}, {k}").unwrap();
            value = format!("%q{d}.table{k}");
        }
        Ok(format!("freeze {out} {value}"))
    }
    fn reify(&self, b: &mut Backend<'_>, i: &Instruction, to: &Ty, take: bool) -> Result<String> {
        let r = i.args[0].reg();
        let c = Conversion::new(b, &self.types[r], to, i.at, take)?;
        if take {
            // No managed destination needs delayed initialization.
            c.define(b)?;
            return Ok(format!(
                "call {} @{}({} %r{r}, ptr null)",
                c.out, c.key, c.input
            ));
        }
        let key = format!("{}.root", c.key);
        if b.symbols.insert(key.clone()) {
            b.conversions
                .insert((self.types[r].clone(), to.clone()), i.at);
            if b.symbols.insert("instance.finish".into()) {
                runtime_ir!(b, "reify.ll");
            }
            writeln!(
                b.output,
                r#"define internal {out} @{key}({input} %x) {{
  %work = alloca ptr
  store ptr null, ptr %work
  %result = call {out} @{convert}({input} %x, ptr %work)
  call void @instance.finish(ptr %work)
  ret {out} %result
}}"#,
                input = c.input,
                out = c.out,
                convert = c.key
            )
            .unwrap();
        }
        Ok(format!("call {} @{key}({} %r{r})", c.out, c.input))
    }
}
impl Backend<'_> {
    pub(super) fn emit_conversions(&mut self) -> Result<()> {
        let conversions = std::mem::take(&mut self.conversions);
        self.node_tags.propagate(
            self.world,
            conversions
                .iter()
                .map(|((a, z), at)| (a.clone(), z.clone(), *at)),
        )?;
        for ((a, z), at) in conversions {
            Conversion::new(self, &a, &z, at, false)?.define(self)?;
        }
        Ok(())
    }
}

struct Conversion<'a> {
    from: &'a Ty,
    to: &'a Ty,
    input: String,
    out: String,
    key: String,
    at: usize,
    take: bool,
}
impl<'a> Conversion<'a> {
    fn new(b: &mut Backend<'_>, from: &'a Ty, to: &'a Ty, at: usize, take: bool) -> Result<Self> {
        from.check_instantiation("local value", at)?;
        to.check_instantiation("local value", at)?;
        let mode = if take { "move." } else { "" };
        Ok(Self {
            take,
            from,
            to,
            at,
            input: layout::ty(b.world, from, at)?,
            out: layout::ty(b.world, to, at)?,
            key: format!("instance.{mode}{}.{}", b.memory_id(from), b.memory_id(to)),
        })
    }
    fn define(&self, b: &mut Backend<'_>) -> Result<()> {
        if !b.symbols.insert(self.key.clone()) {
            return Ok(());
        }
        let mut code = format!(
            "define internal {} @{}({} %x, ptr %work) {{\nentry:\n",
            self.out, self.key, self.input
        );
        crate::recurse(|| self.body(b, &mut code))?;
        writeln!(b.output, "{code}}}").unwrap();
        Ok(())
    }
    fn body(&self, b: &mut Backend<'_>, code: &mut String) -> Result<()> {
        let Self {
            from,
            to,
            ref out,
            at,
            ..
        } = *self;
        if from == to {
            if !self.take {
                b.reference(code, to, "%x", true, at)?;
            }
            writeln!(code, "  ret {out} %x").unwrap();
        } else if from.root() == "#empty" {
            // This field cannot be active in a parametric constructor.
            code.push_str("  unreachable\n");
        } else if let Some(slots) = from.adapter_fields() {
            self.functions(b, code, slots)?;
        } else if let (Ty::Tuple(xs), Ty::Tuple(ys)) = (from, to) {
            self.product(b, code, xs, ys)?;
        } else if from.root() != to.root() {
            return Err(unsupported(
                at,
                format!("invalid local instance {from} to {to}"),
            ));
        } else if self.take && memory::managed(b.world, from) {
            return Err(unsupported(
                at,
                "cannot transfer storage to a changed heap layout",
            ));
        } else if from.root() == "Array" {
            self.array(b, code)?;
        } else if matches!(from.root(), "Graph" | "NodeId") {
            let a = layout::storage(b.world, from, at)?;
            let z = layout::storage(b.world, to, at)?;
            let c = Conversion::new(b, &a, &z, at, self.take)?;
            c.define(b)?;
            writeln!(
                code,
                "  %v = call {out} @{}({} %x, ptr %work)\n  ret {out} %v",
                c.key, self.input
            )
            .unwrap();
        } else if b.world.data.contains_key(from.root()) {
            if memory::managed(b.world, from) {
                self.enqueue(b, code)?;
            } else {
                self.variants(b, code)?;
            }
        } else {
            return Err(unsupported(
                at,
                format!("cannot instantiate {from} as {to}"),
            ));
        }
        Ok(())
    }
    fn functions(&self, b: &mut Backend<'_>, code: &mut String, slots: &[Ty]) -> Result<()> {
        let out = &self.out;
        let table = self.to.adapter_fields();
        let targets = table.unwrap_or(std::slice::from_ref(self.to));
        let mut value = "zeroinitializer".to_owned();
        for (k, ty) in targets.iter().enumerate() {
            let index = slots
                .iter()
                .position(|s| s == ty)
                .ok_or_else(|| unsupported(self.at, format!("missing field adapter for {ty}")))?;
            writeln!(code, "  %f{k} = extractvalue {} %x, {index}", self.input).unwrap();
            if table.is_none() {
                value = format!("%f{k}");
            } else {
                writeln!(
                    code,
                    "  %v{k} = insertvalue {out} {value}, {} %f{k}, {k}",
                    layout::ty(b.world, ty, self.at)?
                )
                .unwrap();
                value = format!("%v{k}");
            }
        }
        b.reference(code, self.to, &value, true, self.at)?;
        writeln!(code, "  ret {out} {value}").unwrap();
        Ok(())
    }
    fn product(&self, b: &mut Backend<'_>, code: &mut String, xs: &[Ty], ys: &[Ty]) -> Result<()> {
        let mut value = "zeroinitializer".to_owned();
        let out = &self.out;
        for (k, (x, y)) in xs.iter().zip(ys).enumerate() {
            let c = Conversion::new(b, x, y, self.at, self.take)?;
            c.define(b)?;
            writeln!(code,"  %x{k} = extractvalue {} %x, {k}\n  %y{k} = call {} @{}({} %x{k}, ptr %work)\n  %v{k} = insertvalue {out} {value}, {} %y{k}, {k}",self.input,c.out,c.key,c.input,c.out).unwrap();
            value = format!("%v{k}");
        }
        writeln!(code, "  ret {out} {value}").unwrap();
        Ok(())
    }
    fn variants(&self, b: &mut Backend<'_>, code: &mut String) -> Result<()> {
        let xs = b.reachable_variants(self.from, self.at)?;
        let mut ys = layout::variants(b.world, self.to, self.at)?;
        let (input, out) = (&self.input, &self.out);
        writeln!(
            code,
            "  %tag = extractvalue {input} %x, 0\n  switch i32 %tag, label %invalid ["
        )
        .unwrap();
        for (k, _) in &xs {
            writeln!(code, "    i32 {k}, label %tag{k}").unwrap();
        }
        code.push_str("  ]\ninvalid:\n  unreachable\n");
        for (k, (_, x)) in xs {
            let y = std::mem::take(&mut ys[k].1);
            writeln!(code, "tag{k}:").unwrap();
            if memory::managed(b.world, self.to) {
                // Nullary nodes were returned as constants before enqueueing.
                if y.is_empty() {
                    code.push_str("  unreachable\n");
                    continue;
                }
                let destroy = b.destructor(self.to, Some(k), self.at)?;
                writeln!(code, "  store ptr @{destroy}, ptr %drop").unwrap();
            }
            // A constructor slot may have different padding from a
            // freestanding tuple. Convert fields at their actual indices.
            let field = k + 1;
            writeln!(
                code,
                "  %t{k} = insertvalue {out} zeroinitializer, i32 {k}, 0"
            )
            .unwrap();
            let mut value = format!("%t{k}");
            for (j, (a, z)) in x.iter().zip(&y).enumerate() {
                let c = Conversion::new(b, a, z, self.at, self.take)?;
                c.define(b)?;
                writeln!(code,
                    "  %x{k}.{j} = extractvalue {input} %x, {field}, {j}\n  %y{k}.{j} = call {} @{}({} %x{k}.{j}, ptr %work)\n  %v{k}.{j} = insertvalue {out} {value}, {} %y{k}.{j}, {field}, {j}",
                    c.out, c.key, c.input, c.out
                ).unwrap();
                value = format!("%v{k}.{j}");
            }
            writeln!(code, "  ret {out} {value}").unwrap();
        }
        Ok(())
    }
    fn array(&self, b: &mut Backend<'_>, code: &mut String) -> Result<()> {
        let c = Conversion::new(
            b,
            array::element(self.from, self.at)?,
            array::element(self.to, self.at)?,
            self.at,
            false,
        )?;
        c.define(b)?;
        let alloc = b.array_allocator(self.to, self.at)?;
        writeln!(
            code,
            r#"  %length = getelementptr %header, ptr %x, i64 1
  %n = load i64, ptr %length, align 1
  %dest = call ptr @{alloc}(i64 %n)
  %out.len = getelementptr %header, ptr %dest, i64 1
  %src = getelementptr i64, ptr %length, i64 1
  %items = getelementptr i64, ptr %out.len, i64 1
  br label %test
test:
  %i = phi i64 [ 0, %entry ], [ %next, %item ]
  %done = icmp eq i64 %i, %n
  br i1 %done, label %exit, label %item
item:
  %p = getelementptr {a}, ptr %src, i64 %i
  %v = load {a}, ptr %p, align 1
  %y = call {z} @{key}({a} %v, ptr %work)
  %q = getelementptr {z}, ptr %items, i64 %i
  store {z} %y, ptr %q, align 1
  %next = add i64 %i, 1
  br label %test
exit:
  ret ptr %dest"#,
            a = c.input,
            z = c.out,
            key = c.key
        )
        .unwrap();
        Ok(())
    }
    fn enqueue(&self, b: &mut Backend<'_>, code: &mut String) -> Result<()> {
        // A constant cannot be reused across different payload layouts.
        // Select the corresponding constant in the destination type.
        let mut empty = Vec::new();
        for (tag, (_, fields)) in layout::variants(b.world, self.to, self.at)?
            .iter()
            .enumerate()
        {
            if fields.is_empty() {
                empty.push((tag, b.static_variant(self.to, tag, self.at)?));
            }
        }
        if !empty.is_empty() {
            code.push_str("  %addr = getelementptr %header, ptr %x, i64 1\n  %tag = load i32, ptr %addr, align 1\n  switch i32 %tag, label %allocate [\n");
            for (tag, _) in &empty {
                writeln!(code, "    i32 {tag}, label %empty{tag}").unwrap();
            }
            code.push_str("  ]\n");
            for (tag, key) in empty {
                writeln!(code, "empty{tag}:\n  ret ptr @{key}").unwrap();
            }
            code.push_str("allocate:\n");
        }
        let payload = |t| layout::payload(b.world, t, self.at);
        let convert = Conversion {
            input: payload(self.from)?,
            out: payload(self.to)?,
            key: format!("{}.fields", self.key),
            ..*self
        };
        let mut fields = format!(
            "define internal {} @{}({} %x, ptr %work, ptr %drop) {{\n",
            convert.out, convert.key, convert.input
        );
        convert.variants(b, &mut fields)?;
        let key = &self.key;
        writeln!(
            b.output,
            r#"{fields}}}
define internal void @{key}.fill(ptr %dest, ptr %x, ptr %work) {{
  store i64 1, ptr %dest
  %drop = getelementptr %header, ptr %dest, i32 0, i32 2
  %src = getelementptr %header, ptr %x, i64 1
  %value = load {a}, ptr %src, align 1
  %result = call {z} @{fields_key}({a} %value, ptr %work, ptr %drop)
  %target = getelementptr %header, ptr %dest, i64 1
  store {z} %result, ptr %target, align 1
  ret void
}}"#,
            a = convert.input,
            z = convert.out,
            fields_key = convert.key
        )
        .unwrap();
        writeln!(
            code,
            r#"  %size = ptrtoint ptr getelementptr ({{%header, {}}}, ptr null, i64 1) to i64
  %dest = call ptr @rc.allocate(ptr null, i64 %size, ptr @{key}.fill)
  store ptr %x, ptr %dest
  %link = getelementptr %header, ptr %dest, i32 0, i32 1
  %head = load ptr, ptr %work
  store ptr %head, ptr %link
  store ptr %dest, ptr %work
  ret ptr %dest"#,
            convert.out
        )
        .unwrap();
        Ok(())
    }
}
