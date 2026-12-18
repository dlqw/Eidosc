use super::*;

pub(super) struct Function<'a> {
    pub trace: Option<report::Trace>,
    pub dictionary: Option<shared::Dictionary>,
    pub borrowed: Set<Reg>,
    pub borrow_calls: Map<Reg, Set<usize>>,
    pub transfers: transfer::Transfers,
    pub scope: Option<usize>,
    pub locations: Vec<(usize, usize)>,
    pub debug_starts: Map<(Label, usize), Vec<debug::Variable>>,
    pub debug_values: Map<Reg, Vec<(usize, usize)>>,
    pub debug_storage: Vec<(usize, Reg)>,
    pub adapters: Adapters,
    pub tables: poly::Tables,
    pub callbacks: Map<Reg, callback::Callback>,
    pub local_targets: Map<Instance, String>,
    pub body: &'a FunctionIr,
    pub types: Vec<Ty>,
    pub repr: Vec<String>,
    pub solver: Solver,
    pub signature: &'a Ty,
    pub code: String,
}
fn predicate(op: &str, t: &Ty) -> Option<&'static str> {
    let float = matches!(t.root(), "f32" | "f64");
    let signed = t.root().starts_with('i');
    Some(match op {
        "==" => {
            if float {
                "fcmp oeq"
            } else {
                "icmp eq"
            }
        }
        "!=" => {
            if float {
                "fcmp une"
            } else {
                "icmp ne"
            }
        }
        "<" => {
            if float {
                "fcmp olt"
            } else if signed {
                "icmp slt"
            } else {
                "icmp ult"
            }
        }
        "<=" => {
            if float {
                "fcmp ole"
            } else if signed {
                "icmp sle"
            } else {
                "icmp ule"
            }
        }
        ">" => {
            if float {
                "fcmp ogt"
            } else if signed {
                "icmp sgt"
            } else {
                "icmp ugt"
            }
        }
        ">=" => {
            if float {
                "fcmp oge"
            } else if signed {
                "icmp sge"
            } else {
                "icmp uge"
            }
        }
        _ => return None,
    })
}
fn incoming(f: &FunctionIr) -> Map<Reg, Vec<String>> {
    let mut joins = Map::<Reg, Vec<String>>::new();
    for (label, b) in f.blocks.iter().enumerate() {
        let mut edge = |e: &Edge, side: &str| {
            for (&p, v) in f.blocks[e.target].params.iter().zip(&e.args) {
                joins
                    .entry(p)
                    .or_default()
                    .push(format!("[ %r{}, %{side}{label} ]", v.reg()));
            }
        };
        match &b.end {
            End::Jump(e) => edge(e, "jump"),
            End::Branch(_, _, a, b) => {
                edge(a, "yes");
                edge(b, "no")
            }
            _ => {}
        }
    }
    joins
}
impl Function<'_> {
    pub fn emit(&mut self, b: &mut Backend<'_>, key: Option<&str>) -> Result<()> {
        self.prepare_debug(b)?;
        let mut joins = incoming(self.body);
        let mut recurrences = Set::new();
        if self.dictionary.is_some() {
            recurrences = self.loop_edges(key.unwrap());
            self.code.push_str("start:\n  br label %bb0\n");
            for (k, &p) in self.body.blocks[0].params.iter().enumerate() {
                let mut edges = vec![format!("[ %initial{p}, %start ]")];
                for i in self
                    .body
                    .blocks
                    .iter()
                    .filter_map(|block| block.code.last())
                {
                    if recurrences.contains(&i.dst) {
                        edges.push(format!("[ %r{}, %again{} ]", i.args[k].reg(), i.dst));
                    }
                }
                joins.insert(p, edges);
            }
        }
        'blocks: for (id, block) in self.body.blocks.iter().enumerate() {
            if self.scope.is_some() {
                self.locations.push((self.code.len(), self.body.at))
            }
            writeln!(self.code, "bb{id}:").unwrap();
            if id != 0 || self.dictionary.is_some() {
                for &p in &block.params {
                    writeln!(
                        self.code,
                        "  %r{p} = phi {} {}",
                        self.repr[p],
                        joins[&p].join(", ")
                    )
                    .unwrap();
                }
            }
            if let Some(trace) = &mut self.trace {
                trace.block = id;
                trace.at = self.body.at;
            }
            for &r in &block.discard {
                self.rc(b, r, false)?
            }
            for (pos, i) in block.code.iter().enumerate() {
                self.debug_bindings(id, pos);
                if self.scope.is_some() {
                    self.locations.push((self.code.len(), i.at))
                }
                let tail = pos + 1 == block.code.len()
                    && matches!(block.end,End::Return(v) if v.reg()==i.dst);
                if let Some(mut trace) = self.trace.take() {
                    trace.instruction(self, b.module, i);
                    self.trace = Some(trace);
                }
                self.before(b, i)?;
                if recurrences.contains(&i.dst) {
                    writeln!(
                        self.code,
                        "  br label %again{0}\nagain{0}:\n  br label %bb0",
                        i.dst
                    )
                    .unwrap();
                    continue 'blocks;
                }
                self.instruction(b, i, tail)?;
                if self.scope.is_some() {
                    for operand in &i.args {
                        if let Operand::Take(r) = operand {
                            self.debug_end(*r);
                        }
                    }
                    if let Op::Construct {
                        reuse: Some(Operand::Take(r)),
                        ..
                    } = i.op
                    {
                        self.debug_end(r);
                    }
                }
                self.after(b, i)?;
            }
            self.debug_bindings(id, block.code.len());
            self.terminate(b, id, &block.end)?;
        }
        self.code.push_str("}\n");
        Ok(())
    }
    fn operand(&self, v: Operand) -> String {
        let r = v.reg();
        format!("{} %r{r}", self.repr[r])
    }
    fn terminate(&mut self, b: &mut Backend<'_>, id: Label, end: &End) -> Result<()> {
        let at = self.body.at;
        let line = match end {
            End::Fail => "unreachable".into(),
            End::Return(v) if self.dictionary.is_some() => {
                if self.dictionary.as_ref().unwrap().forwarded != Some(v.reg()) {
                    writeln!(self.code, "  store {}, ptr %output", self.operand(*v)).unwrap();
                }
                "ret void".into()
            }
            End::Return(v) => format!("ret {}", self.operand(*v)),
            End::Jump(e) => {
                writeln!(self.code, "  br label %jump{id}").unwrap();
                return self.edge(b, e, &format!("jump{id}"));
            }
            End::Branch(test, x, yes, no) => {
                let r = x.reg();
                let cond = match test {
                    Test::True => format!("%r{r}"),
                    Test::Tag(_) if layout::record(b.world, &self.types[r]).is_some() => {
                        "true".into()
                    }
                    Test::Tag(tag) => {
                        let arg = self.load(b, r, &format!("subject{id}"))?;
                        let index = layout::tag_index(b.world, &self.types[r], tag, at)?;
                        writeln!(self.code,"  %tag{id} = extractvalue {arg}, 0\n  %test{id} = icmp eq i32 %tag{id}, {index}").unwrap();
                        format!("%test{id}")
                    }
                    Test::Literal(s) if self.types[r].root() == "Text" => {
                        b.compare_text();
                        let text = b.text_constant(&crate::parse::decode_text(s));
                        writeln!(self.code,"  %cmp{id} = call i32 @text.compare(ptr %r{r}, ptr {text})\n  %test{id} = icmp eq i32 %cmp{id}, 0").unwrap();
                        format!("%test{id}")
                    }
                    Test::Literal(s) => {
                        let arg = self.operand(*x);
                        let literal = layout::literal(s, &self.types[r], at)?;
                        let op = predicate("==", &self.types[r]).unwrap();
                        writeln!(self.code, "  %test{id} = {op} {arg}, {literal}").unwrap();
                        format!("%test{id}")
                    }
                };
                if matches!(x, Operand::Take(_)) {
                    self.debug_end(r);
                    self.rc(b, r, false)?
                }
                writeln!(self.code, "  br i1 {cond}, label %yes{id}, label %no{id}").unwrap();
                self.edge(b, yes, &format!("yes{id}"))?;
                return self.edge(b, no, &format!("no{id}"));
            }
            End::Unset => return Err(unsupported(at, "missing terminator")),
        };
        writeln!(self.code, "  {line}").unwrap();
        Ok(())
    }
    fn instruction(&mut self, b: &mut Backend<'_>, i: &Instruction, tail: bool) -> Result<()> {
        let d = i.dst;
        let repr = &self.repr[d];
        let t = &self.types[d];
        let at = i.at;
        let line = match &i.op {
            Op::Literal(s) if t.root() == "Text" => format!(
                "freeze ptr {}",
                b.text_constant(&crate::parse::decode_text(s))
            ),
            Op::TypeName => format!(
                "freeze ptr {}",
                b.text_constant(
                    &self
                        .solver
                        .resolve(&self.body.types[i.args[0].reg()])
                        .to_string()
                )
            ),
            Op::Literal(s) => format!("freeze {repr} {}", layout::literal(s, t, at)?),
            Op::Tuple => return self.aggregate(b, i, None),
            Op::Array => return self.array(b, i),
            Op::Vector => {
                let mut prev = String::from("poison");
                for (lane, &arg) in i.args.iter().enumerate() {
                    let value = self.operand(arg);
                    writeln!(
                        self.code,
                        "  %vec{d}.{lane} = insertelement {repr} {prev}, {value}, i32 {lane}"
                    )
                    .unwrap();
                    prev = format!("%vec{d}.{lane}");
                }
                format!("freeze {repr} {prev}")
            }
            Op::Construct { .. } if layout::record(b.world, t).is_some() => {
                return self.aggregate(b, i, None);
            }
            Op::Construct { tag, .. } => {
                return self.aggregate(b, i, Some(layout::tag_index(b.world, t, tag, at)?));
            }
            Op::Project(tag, k) => {
                let v = i.args[0];
                let path = if let Some(n) = tag
                    && layout::record(b.world, &self.types[v.reg()]).is_none()
                {
                    format!(
                        "{}, ",
                        layout::tag_index(b.world, &self.types[v.reg()], n, at)? + 1
                    )
                } else {
                    String::new()
                };
                format!(
                    "extractvalue {}, {path}{k}",
                    self.load(b, v.reg(), &format!("product{d}"))?
                )
            }
            Op::Binary(op) => self.binary(b, i, op)?,
            Op::Direct(c) => self.direct(b, i, c, tail)?,
            Op::Closure(_) | Op::Partial(_) if self.callbacks.contains_key(&d) => {
                return self.aggregate(b, i, None);
            }
            Op::Closure(_) | Op::Partial(_) => self.function_value(b, i)?,
            Op::Instantiate | Op::Quantify
                if self.adapters.slots.contains_key(&i.args[0].reg()) =>
            {
                self.instantiate(b, i)?
            }
            Op::Widen => {
                let from = i.args[0].reg();
                if self.repr[from] != self.repr[d] {
                    return Err(unsupported(
                        i.at,
                        "inconsistent closure layout after effect widening",
                    ));
                }
                format!("freeze {} %r{from}", self.repr[d])
            }
            Op::Quantify => self.quantify(b, i)?,
            Op::Instantiate => self.instantiate_data(b, i)?,
            Op::Invoke(name) => self.invoke(b, i, name)?,
            Op::Apply => self.indirect(b, i)?,
            Op::Pack(table) => self.pack(b, i, table)?,
        };
        if self
            .dictionary
            .as_ref()
            .is_some_and(|dict| dict.forwarded == Some(d))
        {
            writeln!(self.code, "  {line}").unwrap();
        } else {
            writeln!(self.code, "  %r{d} = {line}").unwrap();
        }
        Ok(())
    }
    fn aggregate(
        &mut self,
        b: &mut Backend<'_>,
        i: &Instruction,
        tag: Option<usize>,
    ) -> Result<()> {
        let d = i.dst;
        let managed = self.repr[d] == "ptr";
        if managed
            && i.args.is_empty()
            && let Some(index) = tag
        {
            let key = b.static_variant(&self.types[d], index, i.at)?;
            writeln!(self.code, "  %r{d} = freeze ptr @{key}").unwrap();
            return Ok(());
        }
        let repr = if managed {
            layout::payload(b.world, &self.types[d], i.at)?
        } else {
            self.repr[d].clone()
        };
        let mut value = "zeroinitializer".to_owned();
        let path = if let Some(index) = tag {
            writeln!(
                self.code,
                "  %tagged{d} = insertvalue {repr} {value}, i32 {index}, 0"
            )
            .unwrap();
            value = format!("%tagged{d}");
            format!("{}, ", index + 1)
        } else {
            String::new()
        };
        for (k, &v) in i.args.iter().enumerate() {
            let arg = if self.adapters.inputs.contains_key(&(d, k, None)) {
                let (ty, value) = self.argument(b, i, k, None, &format!("field{d}.{k}.arg"))?;
                format!("{} {value}", layout::ty(b.world, &ty, i.at)?)
            } else {
                self.operand(v)
            };
            writeln!(
                self.code,
                "  %field{d}.{k} = insertvalue {repr} {value}, {arg}, {path}{k}"
            )
            .unwrap();
            value = format!("%field{d}.{k}");
        }
        if managed {
            let index = tag.ok_or_else(|| unsupported(i.at, "managed aggregate requires a tag"))?;
            return self.store(b, i, &repr, &value, index);
        }
        writeln!(self.code, "  %r{d} = freeze {repr} {value}").unwrap();
        Ok(())
    }
    fn binary(&mut self, b: &mut Backend<'_>, i: &Instruction, op: &str) -> Result<String> {
        let left = i.args[0];
        let ty = &self.types[left.reg()];
        let repr = &self.repr[left.reg()];
        let elem = if ty.root() == "Simd" {
            ty.parts().1[0]
        } else {
            ty
        };
        let float = matches!(elem.root(), "f32" | "f64");
        let a = self.operand(left);
        let r = i.args[1].reg();
        if ty.root() == "Text" {
            let d = i.dst;
            let pred = predicate(op, &Ty::name("i32")).ok_or_else(|| unsupported(i.at, op))?;
            b.compare_text();
            writeln!(
                self.code,
                "  %cmp.text{d} = call i32 @text.compare({a}, ptr %r{r})"
            )
            .unwrap();
            return Ok(format!("{pred} i32 %cmp.text{d}, 0"));
        }
        if repr.starts_with('{') || repr == "ptr" || ty.root() == "Mask" {
            if !matches!(op, "==" | "!=") {
                return Err(unsupported(i.at, "ordering on composite values"));
            }
            let key = b.equality(ty, i.at)?;
            let call = format!("call i1 @{key}({a}, {repr} %r{r})");
            if op == "==" {
                return Ok(call);
            }
            let d = i.dst;
            writeln!(self.code, "  %same{d} = {call}").unwrap();
            return Ok(format!("xor i1 %same{d}, true"));
        }
        if let Some(int) = crate::numeric::Integer::of(ty)
            && int.bits > 64
            && matches!(op, "*" | "/" | "%")
        {
            let helper = b.wide_arithmetic(int, op, None, ty, i.at)?;
            return Ok(format!("call {repr} @{helper}({a}, {repr} %r{r})"));
        }
        let opcode = match op {
            "+" => {
                if float {
                    "fadd"
                } else {
                    "add"
                }
            }
            "-" => {
                if float {
                    "fsub"
                } else {
                    "sub"
                }
            }
            "*" => {
                if float {
                    "fmul"
                } else {
                    "mul"
                }
            }
            "/" if float => "fdiv",
            "%" if float && b.freestanding => {
                let helper = b.float_remainder(ty, repr, i.at)?;
                return Ok(format!("call {repr} @{helper}({a}, {repr} %r{r})"));
            }
            "%" if float => "frem",
            "/" | "%" => {
                let helper = b.checked_division(op, ty, repr, i.at)?;
                return Ok(format!("call {repr} @{helper}({a}, {repr} %r{r})"));
            }
            _ => predicate(op, elem).ok_or_else(|| unsupported(i.at, op))?,
        };
        Ok(format!("{opcode} {a}, %r{r}"))
    }
    fn direct(
        &mut self,
        b: &mut Backend<'_>,
        i: &Instruction,
        c: &Callee,
        tail: bool,
    ) -> Result<String> {
        let sig = self.solver.resolve(&c.signature);
        let mut args = i.args.iter().map(|&v| self.operand(v)).collect::<Vec<_>>();
        let out = self.repr[i.dst].clone();
        if i.scalar_list_fold() {
            let borrowed = self.borrow_calls.remove(&i.dst).unwrap_or_default();
            let key = b.list_fold(&sig, i.at, self.callbacks.get(&i.args[0].reg()), &borrowed)?;
            return Ok(format!("call {out} @{key}({})", args.join(", ")));
        }
        if i.standard_list_map() {
            let abi = self.tables.abi(b.world, &sig, 2);
            let borrowed = self.borrow_calls.remove(&i.dst).unwrap_or_default();
            let key = b.list_map(&abi, i.at, self.callbacks.get(&i.args[0].reg()), &borrowed)?;
            if let Some(trace) = &mut self.trace {
                trace.record(
                    i.dst,
                    "list map",
                    format_args!("one pass, source %r{}", i.args[1].reg()),
                );
            }
            return Ok(format!("call ptr @{key}({})", args.join(", ")));
        }
        let n = match b.resolve_call(c, &sig, i.at)? {
            dynamic::Target::Symbol(n) => n,
            dynamic::Target::Dispatch(key) => return Ok(format!("call {out} @{key}({})", args[0])),
            dynamic::Target::ArrayMap => {
                if args.len() < 2 {
                    return self.function_value(b, i);
                }
                let abi = self.tables.abi(b.world, &sig, 2);
                if let Some(trace) = &mut self.trace {
                    let (inputs, result) = abi.split(2);
                    let source = i.args[1].reg();
                    if inputs[1] == result {
                        trace.record(
                            i.dst,
                            "array update",
                            format_args!("map %r{source} (copy if shared)"),
                        );
                    } else {
                        trace.record(i.dst, "heap array", "map (different element type)");
                    }
                }
                let key = b.transform(
                    &abi,
                    i.at,
                    array::Transform::Map,
                    self.callbacks.get(&i.args[0].reg()),
                )?;
                return Ok(format!("call ptr @{key}({})", args.join(", ")));
            }
        };
        match b.world.names.get(&n).map(|s| &s.origin) {
            Some(Origin::Function | Origin::Foreign) => {
                if b.world.names[&n].arity != args.len() {
                    return self.function_value(b, i);
                }
                let mut inputs = i
                    .args
                    .iter()
                    .map(|v| self.repr[v.reg()].clone())
                    .collect::<Vec<_>>();
                for (index, arg) in args.iter_mut().enumerate() {
                    if self.adapters.inputs.contains_key(&(i.dst, index, None)) {
                        let (t, value) =
                            self.argument(b, i, index, None, &format!("arg{}.{index}", i.dst))?;
                        inputs[index] = layout::ty(b.world, &t, i.at)?;
                        *arg = format!("{} {value}", inputs[index]);
                    }
                }
                let compatible = tail
                    && self.body.blocks[0]
                        .params
                        .iter()
                        .map(|&r| &self.repr[r])
                        .eq(&inputs)
                    && self
                        .body
                        .tail_compatible(b.world, self.signature, &sig, i, &self.adapters);
                // A later pass may widen an indirect consumer's table.
                // Enforce the original recursive obligation on the final ABI.
                if !compatible && self.body.required_tails.contains(&i.dst) {
                    b.tail_error.get_or_insert_with(|| {
                        Error::new(
                            "E603",
                            i.at,
                            format!(
                                "cannot guarantee constant stack after specializing the call to {n}"
                            ),
                        )
                    });
                }
                let borrowed = self.borrow_calls.remove(&i.dst).unwrap_or_default();
                let continuation = compatible
                    && self.dictionary.is_some()
                    && matches!(b.world.names[&n].origin, Origin::Function);
                let instance = Instance {
                    body: n,
                    tables: self.tables.passing(&sig),
                    signature: sig,
                    borrowed,
                    outputs: self.adapters.slots.get(&i.dst).cloned(),
                };
                let key = if continuation {
                    b.shared_entry(instance, i.at)?
                } else {
                    b.request_with(instance, i.at)?
                };
                b.calls.check(&key, inputs, &out, i.at)?;
                let target = if let Some(dictionary) = &mut self.dictionary {
                    dictionary.target(&mut self.code, key, i.dst, &mut args, continuation)
                } else {
                    format!("@{key}")
                };
                if continuation {
                    return Ok(format!("musttail call void {target}({})", args.join(", ")));
                }
                let prefix = if compatible && self.dictionary.is_none() {
                    "musttail "
                } else if tail {
                    "tail "
                } else {
                    ""
                };
                Ok(format!("{prefix}call {out} {target}({})", args.join(", ")))
            }
            Some(Origin::Builtin) => self.builtin(
                b,
                i,
                &n,
                &self.tables.abi(b.world, &sig, i.args.len()),
                &args,
            ),
            _ => Err(unsupported(i.at, n)),
        }
    }
}
