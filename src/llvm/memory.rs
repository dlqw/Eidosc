//! Inline products own all their pointer fields. Inactive variant slots
//! are zero-initialized and null is the identity for both RC operations.
use super::*;
type ReachableVariant = (usize, (String, Vec<Ty>));

pub(super) use crate::representation::{managed, payload};
fn paths(
    w: &LayoutContext<'_>,
    t: &Ty,
    prefix: &str,
    at: usize,
    out: &mut Vec<String>,
) -> Result<()> {
    if matches!(t.root(), "Graph" | "NodeId") {
        paths(w, &layout::storage(w, t, at)?, prefix, at, out)?
    } else if matches!(t, Ty::Fn(..)) || t.root() == "dyn" {
        out.push(format!("{prefix}, 1"));
    } else if managed(w, t) {
        out.push(prefix.into())
    } else if let Some(entries) = t.adapter_fields() {
        for (i, entry) in entries.iter().enumerate() {
            paths(w, entry, &format!("{prefix}, {i}"), at, out)?
        }
    } else if let Ty::Tuple(fields) = t {
        for (i, field) in fields.iter().enumerate() {
            paths(w, field, &format!("{prefix}, {i}"), at, out)?
        }
    } else if w.data.contains_key(t.root()) {
        paths(w, &payload(w, t, at)?, prefix, at, out)?
    }
    Ok(())
}
fn extract(code: &mut String, repr: &str, path: &str, index: usize) -> String {
    if path.is_empty() {
        return "%value".into();
    }
    writeln!(code, "  %edge{index} = extractvalue {repr} %value{path}").unwrap();
    format!("%edge{index}")
}
fn visit(code: &mut String, visitor: &str, repr: &str, fields: &[String], initial: &str) -> String {
    let mut work = initial.to_owned();
    for (i, path) in fields.iter().enumerate() {
        let ptr = extract(code, repr, path, i);
        writeln!(
            code,
            "  %work{i} = call ptr {visitor}(ptr {ptr}, ptr {work})"
        )
        .unwrap();
        work = format!("%work{i}")
    }
    work
}
impl Backend<'_> {
    /// A nullary variant owns no edges. Give it a full, zeroed payload
    /// because a match may load the aggregate before testing its tag.
    /// The packed outer struct puts the payload exactly one header after
    /// the address, even if an inactive variant has wider SIMD alignment.
    pub(super) fn static_variant(&mut self, t: &Ty, tag: usize, at: usize) -> Result<String> {
        let name = format!("variant.{}.{}", self.memory_id(t), tag);
        if self.symbols.insert(name.clone()) {
            let data = payload(self.world, t, at)?;
            let repr = layout::ty(self.world, &data, at)?;
            let Ty::Tuple(fields) = data else {
                unreachable!()
            };
            let mut init = format!("i32 {tag}");
            for field in &fields[1..] {
                write!(
                    init,
                    ", {} zeroinitializer",
                    layout::ty(self.world, field, at)?
                )
                .unwrap();
            }
            writeln!(self.output,
                "@{name} = private unnamed_addr constant <{{%header, {repr}}}> <{{%header {{i64 -1, ptr null, ptr null}}, {repr} {{{init}}}}}>, align 8"
            ).unwrap();
        }
        Ok(name)
    }

    pub(super) fn ensure_work(&mut self) {
        if self.symbols.insert("work.push".into()) {
            self.ensure_rc();
            runtime_ir!(self, "work.ll");
        }
    }
    pub(super) fn ensure_rc(&mut self) {
        if self.symbols.insert("rc.allocate".into()) {
            self.intrinsic("llvm.umul.with.overflow.i64", "{ i64, i1 }", "i64, i64");
            runtime_ir!(self, "rc.ll");
        }
    }
    /// The header identifies the active variant even during publication.
    /// Closure environments have a single tuple and no discriminant.
    pub(super) fn destructor(&mut self, t: &Ty, tag: Option<usize>, at: usize) -> Result<String> {
        self.ensure_rc();
        let id = self.memory_id(t);
        let key = match tag {
            Some(index) => format!("destroy.node.{id}.{index}"),
            None => format!("destroy.env.{id}"),
        };
        if !self.symbols.insert(key.clone()) {
            return Ok(key);
        }
        // Each nonempty managed variant, including a reused cell or a
        // reified value, installs the visitor for its concrete payload.
        if let Some(index) = tag {
            self.node_tags.register(t, index);
        }
        let storage = tag.map(|_| payload(self.world, t, at)).transpose()?;
        let data = if let (Some(index), Some(Ty::Tuple(slots))) = (tag, &storage) {
            &slots[index + 1]
        } else {
            debug_assert!(matches!(t, Ty::Tuple(_)));
            t
        };
        let mut fields = vec![];
        paths(self.world, data, "", at, &mut fields)?;
        writeln!(
            self.output,
            "define internal ptr @{key}(ptr %cell, ptr %rest, ptr %visit) {{"
        )
        .unwrap();
        if fields.is_empty() {
            self.output.push_str("  ret ptr %rest\n}\n");
            return Ok(key);
        }
        let repr = layout::ty(self.world, data, at)?;
        self.output
            .push_str("  %base = getelementptr %header, ptr %cell, i64 1\n");
        let addr = if let (Some(index), Some(storage)) = (tag, storage) {
            let storage = layout::ty(self.world, &storage, at)?;
            writeln!(
                self.output,
                "  %addr = getelementptr {storage}, ptr %base, i32 0, i32 {}",
                index + 1
            )
            .unwrap();
            "%addr"
        } else {
            "%base"
        };
        writeln!(self.output, "  %value = load {repr}, ptr {addr}, align 1").unwrap();
        let work = visit(&mut self.output, "%visit", &repr, &fields, "%rest");
        writeln!(self.output, "  ret ptr {work}\n}}").unwrap();
        Ok(key)
    }
    /// Every nonempty managed variant requires a concrete visitor.
    /// Static nullary variants have none. Inline products may also be
    /// constructed at ABI boundaries and retain every alternative.
    pub(super) fn has_payload(&self, t: &Ty, tag: usize) -> bool {
        !managed(self.world, t) || self.node_tags.contains(t, tag)
    }

    pub(super) fn reachable_variants(&self, t: &Ty, at: usize) -> Result<Vec<ReachableVariant>> {
        Ok(layout::variants(self.world, t, at)?
            .into_iter()
            .enumerate()
            .filter(|(tag, (_, fields))| fields.is_empty() || self.has_payload(t, *tag))
            .collect())
    }

    pub(super) fn memory_id(&mut self, t: &Ty) -> usize {
        let index = self.memory.len();
        *self.memory.entry(t.clone()).or_insert(index)
    }
    pub(super) fn reference(
        &mut self,
        code: &mut String,
        t: &Ty,
        arg: &str,
        dup: bool,
        at: usize,
    ) -> Result<()> {
        let repr = layout::ty(self.world, t, at)?;
        if !repr.contains("ptr") || matches!(t.root(), "Builder" | "File.Reader" | "File.Writer") {
            return Ok(());
        }
        self.ensure_rc();
        let action = if dup { "dup" } else { "drop" };
        // Reference helpers depend on physical paths, not nominal types.
        // Each heap object already carries its own destructor.
        let mut fields = vec![];
        paths(self.world, t, "", at, &mut fields)?;
        let next = self.references.len();
        let entry = self.references.entry((repr, fields));
        let (repr, fields) = entry.key();
        let id = match &entry {
            std::collections::btree_map::Entry::Occupied(found) => *found.get(),
            std::collections::btree_map::Entry::Vacant(_) => next,
        };
        let key = format!("{action}.{id}");
        if self.symbols.insert(key.clone()) {
            writeln!(self.output, "define internal void @{key}({repr} %value) {{").unwrap();
            if dup {
                for (i, path) in fields.iter().enumerate() {
                    let ptr = extract(&mut self.output, repr, path, i);
                    writeln!(self.output, "  call void @rc.dup(ptr {ptr})").unwrap();
                }
            } else {
                let work = visit(&mut self.output, "@rc.release", repr, fields, "null");
                writeln!(self.output, "  call void @rc.drain(ptr {work})").unwrap();
            }
            self.output.push_str("  ret void\n}\n");
        }
        writeln!(code, "  call void @{key}({repr} {arg})").unwrap();
        entry.or_insert(next);
        Ok(())
    }
}
pub(super) fn array_edges(
    w: &LayoutContext<'_>,
    item: &Ty,
    out: &mut String,
    at: usize,
) -> Result<()> {
    let repr = layout::ty(w, item, at)?;
    let mut fields = vec![];
    paths(w, item, "", at, &mut fields)?;
    if fields.is_empty() {
        out.push_str("  ret ptr %rest\n");
        return Ok(());
    }
    let mut body = String::new();
    let work = visit(&mut body, "%visit", &repr, &fields, "%pending");
    writeln!(
        out,
        r#"entry:
  %len = getelementptr %header, ptr %cell, i64 1
  %n = load i64, ptr %len, align 1
  %data = getelementptr i64, ptr %len, i64 1
  br label %test
test:
  %i = phi i64 [ 0, %entry ], [ %next, %read ]
  %pending = phi ptr [ %rest, %entry ], [ {work}, %read ]
  %end = icmp eq i64 %i, %n
  br i1 %end, label %done, label %read
read:
  %addr = getelementptr {repr}, ptr %data, i64 %i
  %value = load {repr}, ptr %addr, align 1
{body}  %next = add i64 %i, 1
  br label %test
done:
  ret ptr %pending"#
    )
    .unwrap();
    Ok(())
}
impl emit::Function<'_> {
    pub(super) fn rc(&mut self, b: &mut Backend<'_>, r: Reg, dup: bool) -> Result<()> {
        if !self.repr[r].contains("ptr") || !dup && self.borrowed.contains(&r) {
            return Ok(());
        }
        let before = self.code.len();
        b.reference(
            &mut self.code,
            &self.types[r],
            &format!("%r{r}"),
            dup,
            self.body.at,
        )?;
        if self.code.len() != before
            && let Some(trace) = &mut self.trace
        {
            trace.record(r, if dup { "retain" } else { "release" }, &self.types[r]);
        }
        Ok(())
    }
    pub(super) fn before(&mut self, b: &mut Backend<'_>, i: &Instruction) -> Result<()> {
        if !i.op.borrows_inputs() {
            for (k, &arg) in i.args.iter().enumerate() {
                if let Operand::Dup(r) = arg
                    && !self
                        .borrow_calls
                        .get(&i.dst)
                        .is_some_and(|args| args.contains(&k))
                {
                    self.rc(b, r, true)?
                }
            }
        }
        Ok(())
    }
    pub(super) fn after(&mut self, b: &mut Backend<'_>, i: &Instruction) -> Result<()> {
        match &i.op {
            Op::Project(tag, field) => return self.project_ownership(b, i, tag.as_deref(), *field),
            Op::Instantiate | Op::Quantify if self.transfers.instances.contains(&i.dst) => {}
            Op::Instantiate | Op::Quantify
                if self.adapters.slots.contains_key(&i.args[0].reg()) =>
            {
                self.rc(b, i.dst, true)?;
                if let Operand::Take(r) = i.args[0] {
                    self.rc(b, r, false)?
                }
            }
            op if op.borrows_inputs() => {
                for v in &i.args {
                    if let Operand::Take(r) = v {
                        self.rc(b, *r, false)?
                    }
                }
            }
            _ => {}
        }
        if i.unused && !i.op.reads_element() {
            self.rc(b, i.dst, false)?
        }
        Ok(())
    }
    pub(super) fn edge(&mut self, b: &mut Backend<'_>, e: &Edge, label: &str) -> Result<()> {
        writeln!(self.code, "{label}:").unwrap();
        if self.scope.is_some() {
            for operand in &e.args {
                if let Operand::Take(r) = operand {
                    self.debug_end(*r);
                }
            }
        }
        for &r in &e.drops {
            self.debug_end(r);
            self.rc(b, r, false)?
        }
        for (&arg, param) in e.args.iter().zip(&self.body.blocks[e.target].params) {
            // Mixed joins need one owner on every path. A borrowed value
            // has no local reference to transfer, even on its final use.
            if !self.borrowed.contains(param)
                && (matches!(arg, Operand::Dup(_)) || self.borrowed.contains(&arg.reg()))
            {
                self.rc(b, arg.reg(), true)?
            }
        }
        writeln!(self.code, "  br label %bb{}", e.target).unwrap();
        Ok(())
    }
    pub(super) fn load(&mut self, b: &Backend<'_>, r: Reg, name: &str) -> Result<String> {
        if self.repr[r] != "ptr" {
            return Ok(format!("{} %r{r}", self.repr[r]));
        }
        let payload = payload(b.world, &self.types[r], self.body.at)?;
        let repr = layout::ty(b.world, &payload, self.body.at)?;
        writeln!(self.code,"  %{name}.addr = getelementptr %header, ptr %r{r}, i64 1\n  %{name} = load {repr}, ptr %{name}.addr, align 1").unwrap();
        Ok(format!("{repr} %{name}"))
    }
    pub(super) fn store(
        &mut self,
        b: &mut Backend<'_>,
        i: &Instruction,
        repr: &str,
        value: &str,
        tag: usize,
    ) -> Result<()> {
        let d = i.dst;
        let destroy = b.destructor(&self.types[d], Some(tag), i.at)?;
        let candidate = match i.op {
            Op::Construct {
                reuse: Some(Operand::Take(r)),
                ..
            } if self.types[r] == self.types[d] => format!("%r{r}"),
            Op::Construct {
                reuse: Some(Operand::Take(r)),
                ..
            } => {
                // A quantified field can have different physical adapter tables.
                self.rc(b, r, false)?;
                "null".into()
            }
            _ => "null".into(),
        };
        writeln!(self.code,"  %size{d} = ptrtoint ptr getelementptr ({{%header, {repr}}}, ptr null, i64 1) to i64\n  %r{d} = call ptr @rc.allocate(ptr {candidate}, i64 %size{d}, ptr @{destroy})\n  %addr{d} = getelementptr %header, ptr %r{d}, i64 1\n  store {repr} {value}, ptr %addr{d}, align 1").unwrap();
        Ok(())
    }
}
