//! A dynamic value owns one receiver, independent of the number of methods.
//! Its constant table stores one typed entry per protocol slot. An entry
//! consumes the receiver at the first arrow; later arrows use normal closures.
use super::*;

pub(super) enum Target {
    Symbol(String),
    ArrayMap,
    Dispatch(String),
}
pub(super) struct Table {
    name: String,
    object: Ty,
    receiver: Ty,
    entries: Vec<String>,
    at: usize,
}
impl Table {
    fn emit(self, output: &mut String) {
        writeln!(
            output,
            "@{} = private constant [{} x ptr] [{}]",
            self.name,
            self.entries.len(),
            self.entries.join(", ")
        )
        .unwrap();
    }
}
impl Backend<'_> {
    pub(super) fn resolve_call(&mut self, c: &Callee, sig: &Ty, at: usize) -> Result<Target> {
        if let Evidence::Dynamic(class) | Evidence::Parameter(class) = &c.evidence
            && sig.dynamic_receiver(class)
        {
            return self.dispatch(class, &c.name, sig, at).map(Target::Dispatch);
        }
        let key = c
            .specialized_target(self.world, sig)
            .ok_or_else(|| unsupported(at, format!("unresolved protocol method {}", c.name)))?;
        Ok(
            if let Some(method) = key.strip_prefix("Graph.")
                && matches!(
                    self.world.names.get(&key).map(|s| &s.origin),
                    Some(Origin::Builtin)
                )
            {
                Target::Symbol(format!("#graph.{method}"))
            } else if key == "#map_array" {
                Target::ArrayMap
            } else {
                Target::Symbol(key)
            },
        )
    }
    fn dispatch(&mut self, class: &str, method: &str, sig: &Ty, at: usize) -> Result<String> {
        let protocol = self.world.dynamic(class, at)?;
        let (inputs, out) = sig.split(1);
        if inputs[0]
            .parts()
            .1
            .first()
            .is_none_or(|p| p.root() != class)
        {
            return Err(unsupported(
                at,
                "receiver does not implement the requested protocol",
            ));
        }
        let index = protocol
            .methods
            .keys()
            .position(|n| n == method.rsplit('.').next().unwrap())
            .ok_or_else(|| unsupported(at, "invalid protocol slot"))?;
        let key = format!("dispatch.{}.{index}", self.memory_id(&inputs[0]));
        if self.symbols.insert(key.clone()) {
            let repr = layout::ty(self.world, &out, at)?;
            writeln!(
                self.output,
                r#"define internal {repr} @{key}({{ptr,ptr}} %object) {{
  %table = extractvalue {{ptr,ptr}} %object, 0
  %env = extractvalue {{ptr,ptr}} %object, 1
  %slot = getelementptr ptr, ptr %table, i64 {index}
  %entry = load ptr, ptr %slot
  %out = tail call {repr} %entry(ptr %env)
  ret {repr} %out
}}"#
            )
            .unwrap();
        }
        Ok(key)
    }
    fn table(
        &mut self,
        obj: &Ty,
        receiver: &Ty,
        dictionary: &Dictionary,
        at: usize,
    ) -> Result<String> {
        let name = format!("table.{}.{}", self.memory_id(obj), self.memory_id(receiver));
        if !self.symbols.insert(name.clone()) {
            return Ok(name);
        }
        let mut entries = Vec::new();
        for (index, slot) in dictionary.slots.iter().enumerate() {
            let Ty::Fn(_, fx, out) = &slot.signature else {
                return Err(unsupported(at, "invalid protocol slot"));
            };
            let sig = receiver.clone().arrow((**fx).clone(), (**out).clone());
            let entry = format!("{name}.{index}");
            self.thunk(&entry, &slot.name, &sig, at)?;
            entries.push(format!("ptr @{entry}"));
        }
        self.tables.push(Table {
            name: name.clone(),
            object: obj.clone(),
            receiver: receiver.clone(),
            entries,
            at,
        });
        Ok(name)
    }
    /// Generating a receiver printer can demand printers for other packed
    /// values. Only tables in that transitive set need the extra entry.
    pub(super) fn emit_tables(&mut self) -> Result<()> {
        loop {
            // A new step can discover a dynamic field, and its receiver
            // can in turn require more structural printers.
            self.emit_display_steps()?;
            let Some(index) = self
                .tables
                .iter()
                .position(|table| self.display_steps.contains_key(&table.object))
            else {
                break;
            };
            let mut table = self.tables.swap_remove(index);
            let step = self.display_step(&table.receiver, table.at)?;
            let entry = format!("{}.print", table.name);
            writeln!(
                self.output,
                r#"define internal void @{entry}(ptr %work, ptr %env) {{
  %base = getelementptr %header, ptr %env, i64 1
  call void @display.push(ptr %work, ptr @{step}, ptr %base, i64 0)
  ret void
}}"#
            )
            .unwrap();
            table.entries.push(format!("ptr @{entry}"));
            table.emit(&mut self.output);
        }
        for table in self.tables.drain(..) {
            table.emit(&mut self.output);
        }
        Ok(())
    }
    fn thunk(&mut self, entry: &str, method: &str, sig: &Ty, at: usize) -> Result<()> {
        let key = self.world.method(method, sig).ok_or_else(|| {
            unsupported(at, format!("missing implementation of {method} for {sig}"))
        })?;
        let arity = self.world.names[&key].arity;
        let target = self.request(&key, sig, at)?;
        let (inputs, out) = sig.split(1);
        let repr = layout::ty(self.world, &out, at)?;
        let mut code = format!("define internal {repr} @{entry}(ptr %env) {{\n");
        let values = self.unpack(&mut code, &inputs, at)?;
        let expr = if arity == 1 {
            let input = layout::ty(self.world, &inputs[0], at)?;
            self.calls.check(&target, vec![input.clone()], &repr, at)?;
            format!("tail call {repr} @{target}({input} {})", values[0])
        } else {
            let next = self.adapter(&target, &inputs, &out, arity - 1, at)?;
            self.capture(&mut code, &next, &inputs, &values, "bound", at)?
        };
        writeln!(code, "  %result = {expr}\n  ret {repr} %result\n}}").unwrap();
        self.output.push_str(&code);
        Ok(())
    }
}
impl emit::Function<'_> {
    pub(super) fn pack(
        &mut self,
        b: &mut Backend<'_>,
        i: &Instruction,
        dictionary: &Dictionary,
    ) -> Result<String> {
        let v = i.args[0].reg();
        dictionary.verify(
            b.world,
            &self.body.types[i.dst],
            &self.body.types[v],
            Some(&self.solver),
            i.at,
        )?;
        let t = &self.types[v];
        if t == &self.types[i.dst] {
            return Ok(format!("freeze {{ptr,ptr}} %r{v}"));
        }
        let table = b.table(&self.types[i.dst], t, dictionary, i.at)?;
        b.capture(
            &mut self.code,
            &table,
            std::slice::from_ref(t),
            &[format!("%r{v}")],
            &format!("box{}", i.dst),
            i.at,
        )
    }
}
