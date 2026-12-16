//! Move distinct fields at their final projection. An exclusive parent
//! can give away multiple edges before destruction or storage reuse.
//! Shared parents remain immutable, including on the allocation fallback.
use super::*;

#[derive(Default)]
pub(super) struct Transfers {
    pub(super) instances: Set<Reg>,
    pub(super) overwritten: Set<Reg>,
    // Projection destinations that acquire the original field reference.
    pub(super) moves: Set<Reg>,
    // Inline values are SSA aggregates. Remove all transferred edges at
    // the final use, even if the last projection itself is unmanaged.
    inline: Map<Reg, Vec<(usize, Reg)>>,
}

#[derive(Default)]
struct Candidate<'a> {
    last: Option<Reg>,
    tag: Option<&'a str>,
    seen: Set<usize>,
}

/// A pattern can inspect a field without owning it when the whole path
/// from a still-live value to the test is a contiguous chain of projections.
/// Verified Take operands give each temporary exactly one use. Stop at a
/// Dup root: its original edge cannot be released until after the test.
/// In particular, never borrow through a consuming projection from a local
/// owner, which would otherwise be destroyed before the branch.
pub(super) fn borrow_test_fields(f: &FunctionIr, borrowed: &mut Set<Reg>, repr: &[String]) {
    for block in &f.blocks {
        let End::Branch(_, Operand::Take(mut subject), ..) = block.end else {
            continue;
        };
        for (pos, i) in block.code.iter().enumerate().rev() {
            if i.dst != subject || !matches!(i.op, Op::Project(..)) {
                break;
            }
            let parent = i.args[0];
            if matches!(parent, Operand::Dup(_)) || borrowed.contains(&parent.reg()) {
                borrowed.extend(
                    block.code[pos..]
                        .iter()
                        .map(|p| p.dst)
                        .filter(|&r| repr[r].contains("ptr")),
                );
                break;
            }
            subject = parent.reg();
        }
    }
}

impl Transfers {
    pub(super) fn analyze(f: &FunctionIr, borrowed: &Set<Reg>, repr: &[String]) -> Result<Self> {
        let mut plan = Self::default();
        if f.blocks.iter().flat_map(|b| &b.code).any(|i| {
            i.op.reads_element()
                && matches!(i.args[0], Operand::Dup(_))
                && !i.unused
                && repr[i.dst].contains("ptr")
                && !borrowed.contains(&i.args[0].reg())
        }) {
            plan.overwritten = f.overwritten_elements()?;
        }
        for block in &f.blocks {
            let mut candidates = Map::new();
            for i in block.code.iter().rev() {
                if let Op::Construct {
                    reuse: Some(Operand::Take(parent)),
                    ..
                } = i.op
                {
                    candidates.insert(parent, Candidate::default());
                }
                if let Op::Project(tag, field) = &i.op {
                    let arg = i.args[0];
                    let parent = arg.reg();
                    if borrowed.contains(&parent) || !repr[parent].contains("ptr") {
                        continue;
                    }
                    if matches!(arg, Operand::Take(_)) {
                        candidates.insert(
                            parent,
                            Candidate {
                                last: Some(i.dst),
                                ..Default::default()
                            },
                        );
                    }
                    let Some(c) = candidates.get_mut(&parent) else {
                        continue;
                    };
                    if !c.seen.is_empty() && c.tag != tag.as_deref() {
                        candidates.remove(&parent);
                        continue;
                    }
                    c.tag = tag.as_deref();
                    if c.seen.insert(*field) && !i.unused && repr[i.dst].contains("ptr") {
                        plan.moves.insert(i.dst);
                        if repr[parent] != "ptr" {
                            let last = c.last.expect("only heap cells can be reused");
                            plan.inline.entry(last).or_default().push((*field, i.dst));
                        }
                    }
                } else {
                    // An intervening use can inspect every field of its input.
                    for arg in &i.args {
                        candidates.remove(&arg.reg());
                    }
                }
            }
        }
        Ok(plan)
    }
}

impl emit::Function<'_> {
    pub(super) fn project_ownership(
        &mut self,
        b: &mut Backend<'_>,
        i: &Instruction,
        tag: Option<&str>,
        field: usize,
    ) -> Result<()> {
        let d = i.dst;
        let parent = i.args[0].reg();
        if self.borrowed.contains(&d) {
            debug_assert!(self.borrowed.contains(&parent) || matches!(i.args[0], Operand::Dup(_)));
            return Ok(());
        }
        let consumed = matches!(i.args[0], Operand::Take(_)) && !self.borrowed.contains(&parent);
        if consumed && let Some(fields) = self.transfers.inline.get(&d) {
            let variant = tag
                .filter(|_| layout::record(b.world, &self.types[parent]).is_none())
                .map(|name| layout::tag_index(b.world, &self.types[parent], name, i.at))
                .transpose()?;
            let prefix = variant.map(|v| format!("{}, ", v + 1)).unwrap_or_default();
            let mut rest = format!("%r{parent}");
            for &(slot, reg) in fields {
                writeln!(
                    self.code,
                    "  %rest{d}.{slot} = insertvalue {} {rest}, {} zeroinitializer, {prefix}{slot}",
                    self.repr[parent], self.repr[reg]
                )
                .unwrap();
                rest = format!("%rest{d}.{slot}");
            }
            return b.reference(&mut self.code, &self.types[parent], &rest, false, i.at);
        }
        if !self.transfers.moves.contains(&d) {
            if !i.unused {
                self.rc(b, d, true)?;
            }
            if consumed {
                self.rc(b, parent, false)?
            }
            return Ok(());
        }
        if self.repr[parent] != "ptr" {
            return Ok(());
        }
        let child = &self.repr[d];
        let variant = tag
            .map(|name| layout::tag_index(b.world, &self.types[parent], name, i.at))
            .transpose()?;
        let variant =
            variant.ok_or_else(|| unsupported(i.at, "managed projection requires a tag"))?;
        let key = b.transfer(&self.types[parent], variant, field, consumed, i.at)?;
        writeln!(
            self.code,
            "  call void @{key}(ptr %r{parent}, {child} %r{d})"
        )
        .unwrap();
        Ok(())
    }
}

impl Backend<'_> {
    fn transfer(
        &mut self,
        owner: &Ty,
        variant: usize,
        field: usize,
        consumed: bool,
        at: usize,
    ) -> Result<String> {
        self.ensure_rc();
        let mode = if consumed { "take" } else { "reuse" };
        let key = format!("move.{mode}.{}.{variant}.{field}", self.memory_id(owner));
        if !self.symbols.insert(key.clone()) {
            return Ok(key);
        }
        let fields = &layout::variants(self.world, owner, at)?[variant].1;
        let child = &fields[field];
        let ty = layout::ty(self.world, child, at)?;
        let payload = layout::payload(self.world, owner, at)?;
        let slot = variant + 1;
        let mut code = format!(
            r#"define internal void @{key}(ptr %owner, {ty} %child) {{
  %count = call i64 @rc.count(ptr %owner)
  %only = icmp eq i64 %count, 1
  br i1 %only, label %unique, label %shared
shared:
"#
        );
        self.reference(&mut code, child, "%child", true, at)?;
        if consumed {
            self.reference(&mut code, owner, "%owner", false, at)?;
        }
        writeln!(
            code,
            "  ret void\nunique:\n  %base = getelementptr %header, ptr %owner, i64 1"
        )
        .unwrap();
        if consumed {
            for (index, sibling) in fields.iter().enumerate() {
                if index == field {
                    continue;
                }
                let repr = layout::ty(self.world, sibling, at)?;
                if !repr.contains("ptr") {
                    continue;
                }
                writeln!(code,"  %addr{index} = getelementptr {payload}, ptr %base, i32 0, i32 {slot}, i32 {index}\n  %sibling{index} = load {repr}, ptr %addr{index}, align 1").unwrap();
                self.reference(&mut code, sibling, &format!("%sibling{index}"), false, at)?;
            }
            code.push_str("  call void @host.free(ptr %owner)\n");
        } else {
            // The allocation helper will run the destructor on the remaining
            // fields. Null is neutral for every managed edge in the moved value.
            writeln!(code,"  %addr = getelementptr {payload}, ptr %base, i32 0, i32 {slot}, i32 {field}\n  store {ty} zeroinitializer, ptr %addr, align 1").unwrap();
        }
        code.push_str("  ret void\n}\n");
        self.output.push_str(&code);
        Ok(key)
    }
}
