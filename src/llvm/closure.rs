//! A function value contains a unary code pointer and an owned environment.
//! Adapters flatten a saturated call only after the last input has arrived.
use super::*;

impl emit::Function<'_> {
    pub(super) fn indirect(&mut self, b: &mut Backend<'_>, i: &Instruction) -> Result<String> {
        let d = i.dst;
        let f = i.args[0].reg();
        let (actual, value) = self.argument(b, i, 1, None, &format!("indirect{d}"))?;
        let input_repr = layout::ty(b.world, &actual, i.at)?;
        let Ty::Fn(input, _, output) = &self.types[f] else {
            return Err(unsupported(i.at, "indirect call requires a unary closure"));
        };
        if layout::ty(
            b.world,
            &b.rank.input(&self.tables.physical(b.world, input)),
            i.at,
        )? != input_repr
            || layout::ty(b.world, &self.tables.output(b.world, output), i.at)? != self.repr[d]
        {
            return Err(unsupported(i.at, "incompatible unary closure layout"));
        }
        writeln!(self.code,"  %invoke{d} = extractvalue {{ptr, ptr}} %r{f}, 0\n  %env{d} = extractvalue {{ptr, ptr}} %r{f}, 1").unwrap();
        Ok(format!(
            "call {} %invoke{d}(ptr %env{d}, {input_repr} {value})",
            self.repr[d]
        ))
    }
    pub(super) fn closure(
        &mut self,
        b: &mut Backend<'_>,
        i: &Instruction,
        ty: &Ty,
        id: &str,
    ) -> Result<String> {
        let at = i.at;
        let mut specialization = self.solver.clone();
        let source = specialization.resolve(&self.body.types[i.dst]);
        let (logical, suffix) = crate::representation::logical_entry(&source, ty);
        specialization.accept(&logical, &source, at)?;
        let mut held = Vec::new();
        let mut values = Vec::new();
        for index in 0..i.args.len() {
            let signature = matches!(i.op, Op::Closure(_)).then_some(ty);
            let (t, v) = self.argument(b, i, index, signature, &format!("{id}.arg{index}"))?;
            held.push(t);
            values.push(v);
        }
        let layouts = self.tables.with_suffix(&specialization, suffix);
        let logical = specialization.resolve(&logical);
        let plan = partial::Plan::resolve(b, i, &logical, &layouts, specialization)?;
        let entry = plan.entry(b, &held, &logical)?;
        b.capture(&mut self.code, &entry, &held, &values, id, at)
    }
}

impl Backend<'_> {
    pub(super) fn lifted_name(&mut self) -> String {
        self.lifted += 1;
        format!("lifted.{}", self.lifted)
    }
    pub(super) fn wrapper(
        &mut self,
        n: &str,
        sig: &Ty,
        borrowed: Set<usize>,
        at: usize,
    ) -> Result<String> {
        let body = self.module.intrinsic(self.world, n, sig, at)?;
        let name = self.lifted_name();
        self.emit_body(
            &body,
            Job {
                instance: Instance {
                    borrowed,
                    ..Instance::ordinary(n, sig)
                },
                symbol: name.clone(),
                solver: self.world.solver.isolated(),
            },
        )?;
        Ok(name)
    }
    pub(super) fn adapter(
        &mut self,
        key: &str,
        held: &[Ty],
        ty: &Ty,
        left: usize,
        at: usize,
    ) -> Result<String> {
        let cache = (key.to_owned(), held.to_vec(), ty.clone());
        if let Some(name) = self.adapters.get(&cache) {
            return Ok(name.clone());
        }
        let Ty::Fn(x, _, out) = ty else {
            return Err(unsupported(at, "adapter requires an arrow"));
        };
        let name = format!("apply.{}", self.adapters.len());
        self.adapters.insert(cache, name.clone());
        let input = layout::ty(self.world, x, at)?;
        let result = layout::ty(self.world, out, at)?;
        let mut code = format!("define internal {result} @{name}(ptr %env, {input} %arg) {{\n");
        let mut values = self.unpack(&mut code, held, at)?;
        values.push("%arg".into());
        let mut types = held.to_vec();
        types.push((**x).clone());
        let expr = if left == 1 {
            let inputs = types
                .iter()
                .map(|t| layout::ty(self.world, t, at))
                .collect::<Result<Vec<_>>>()?;
            let args = inputs
                .iter()
                .zip(values)
                .map(|(repr, v)| format!("{repr} {v}"))
                .collect::<Vec<_>>();
            self.calls.check(key, inputs, &result, at)?;
            format!("tail call {result} @{key}({})", args.join(", "))
        } else {
            let next = self.adapter(key, &types, out, left - 1, at)?;
            self.capture(&mut code, &next, &types, &values, "next", at)?
        };
        writeln!(code, "  %result = {expr}\n  ret {result} %result\n}}").unwrap();
        self.output.push_str(&code);
        Ok(name)
    }
    pub(super) fn unpack(
        &mut self,
        code: &mut String,
        held: &[Ty],
        at: usize,
    ) -> Result<Vec<String>> {
        if held.is_empty() {
            return Ok(vec![]);
        }
        self.ensure_rc();
        let data = Ty::Tuple(held.to_vec());
        let repr = layout::ty(self.world, &data, at)?;
        writeln!(code,"  %base = getelementptr %header, ptr %env, i64 1\n  %saved = load {repr}, ptr %base, align 1").unwrap();
        // Keep a shared environment alive until its fields have been retained.
        // The last thread releasing it may otherwise destroy those fields first.
        code.push_str("  %refs = call i64 @rc.count(ptr %env)\n  %last = icmp eq i64 %refs, 1\n  br i1 %last, label %move, label %copy\nmove:\n  call void @host.free(ptr %env)\n  br label %invoke\ncopy:\n");
        self.reference(code, &data, "%saved", true, at)?;
        code.push_str("  %work = call ptr @rc.release(ptr %env, ptr null)\n  call void @rc.drain(ptr %work)\n  br label %invoke\ninvoke:\n");
        let mut values = vec![];
        for i in 0..held.len() {
            writeln!(code, "  %x{i} = extractvalue {repr} %saved, {i}").unwrap();
            values.push(format!("%x{i}"));
        }
        Ok(values)
    }
    pub(super) fn capture(
        &mut self,
        code: &mut String,
        entry: &str,
        held: &[Ty],
        values: &[String],
        id: &str,
        at: usize,
    ) -> Result<String> {
        let first = format!("insertvalue {{ptr, ptr}} zeroinitializer, ptr @{entry}, 0");
        if held.is_empty() {
            return Ok(first);
        }
        let data = Ty::Tuple(held.to_vec());
        let repr = layout::ty(self.world, &data, at)?;
        let destroy = self.destructor(&data, None, at)?;
        let mut state = "zeroinitializer".to_owned();
        for (i, (field, v)) in held.iter().zip(values).enumerate() {
            let t = layout::ty(self.world, field, at)?;
            writeln!(
                code,
                "  %{id}.{i} = insertvalue {repr} {state}, {t} {v}, {i}"
            )
            .unwrap();
            state = format!("%{id}.{i}");
        }
        writeln!(code,"  %{id}.size = ptrtoint ptr getelementptr ({{%header, {repr}}}, ptr null, i64 1) to i64\n  %{id}.env = call ptr @rc.allocate(ptr null, i64 %{id}.size, ptr @{destroy})\n  %{id}.base = getelementptr %header, ptr %{id}.env, i64 1\n  store {repr} {state}, ptr %{id}.base, align 1\n  %{id}.fn = {first}").unwrap();
        Ok(format!(
            "insertvalue {{ptr, ptr}} %{id}.fn, ptr %{id}.env, 1"
        ))
    }
}

impl emit::Function<'_> {
    /// The lifted body uses the caller's type variables. Cache it within
    /// this specialization, where even captures absent from the signature
    /// are guaranteed to have the same types and layouts.
    pub(super) fn invoke(
        &mut self,
        b: &mut Backend<'_>,
        i: &Instruction,
        name: &str,
    ) -> Result<String> {
        let child = &b.module.bodies[name];
        let signature = self.solver.resolve(&child.signature);
        let visible = Ty::Tuple(
            std::iter::once(signature.clone())
                .chain(
                    i.args
                        .iter()
                        .take(i.args.len() - child.arity)
                        .map(|v| self.solver.resolve(&self.body.types[v.reg()])),
                )
                .collect(),
        );
        let instance = Instance {
            tables: self.tables.passing(&visible),
            borrowed: self.borrow_calls.remove(&i.dst).unwrap_or_default(),
            outputs: self.adapters.slots.get(&i.dst).cloned(),
            body: name.to_owned(),
            signature,
        };
        let target = self
            .local_targets
            .entry(instance)
            .or_insert_with_key(|key| b.lift(key.clone(), self.solver.clone()));
        let inputs = i.args.iter().map(|v| self.repr[v.reg()].clone()).collect();
        let result = &self.repr[i.dst];
        b.calls.check(target, inputs, result, i.at)?;
        let args = i
            .args
            .iter()
            .map(|v| format!("{} %r{}", self.repr[v.reg()], v.reg()))
            .collect::<Vec<_>>();
        Ok(format!("call {result} @{target}({})", args.join(", ")))
    }
}
