//! A local callback consumed only by collection loops need not escape. Preserve the
//! capture site, pass its fields by value and call the lifted body directly.
//! Both branches of a curried fold must be saturated before flattening it.
use super::*;

pub(super) struct Callback {
    target: Option<(String, Vec<String>)>,
    pub borrows_item: bool,
    pub repr: String,
    pub setup: String,
    pub retain: String,
    pub release: String,
    pub prefix: String,
}
impl Callback {
    pub fn indirect() -> Self {
        Self {
            target: None,
            borrows_item: false,
            repr: "{ptr,ptr}".into(),
            setup: "  %fn = extractvalue {ptr,ptr} %f, 0\n  %env = extractvalue {ptr,ptr} %f, 1\n".into(),
            retain: "  call void @rc.dup(ptr %env)\n".into(),
            release: "  %work = call ptr @rc.release(ptr %env, ptr null)\n  call void @rc.drain(ptr %work)\n".into(),
            prefix: "%fn(ptr %env, ".into(),
        }
    }

    fn direct(
        b: &mut Backend<'_>,
        key: String,
        held: Vec<Ty>,
        borrowed: &Set<usize>,
        borrows_item: bool,
        at: usize,
    ) -> Result<Self> {
        let data = Ty::Tuple(held.clone());
        let repr = layout::ty(b.world, &data, at)?;
        let mut captures = Vec::with_capacity(held.len());
        let mut setup = String::new();
        let mut retain = String::new();
        let mut prefix = format!("@{key}(");
        for (k, t) in held.iter().enumerate() {
            writeln!(setup, "  %cap{k} = extractvalue {repr} %f, {k}").unwrap();
            if !borrowed.contains(&k) {
                b.reference(&mut retain, t, &format!("%cap{k}"), true, at)?;
            }
            let input = layout::ty(b.world, t, at)?;
            write!(prefix, "{input} %cap{k}, ").unwrap();
            captures.push(input);
        }
        let mut release = String::new();
        b.reference(&mut release, &data, "%f", false, at)?;
        Ok(Self {
            target: Some((key, captures)),
            borrows_item,
            repr,
            setup,
            retain,
            release,
            prefix,
        })
    }
    /// Verify the operands as actually emitted by the array loop. The
    /// function's logical signature can hide projected adapter layouts.
    pub fn check(
        &self,
        b: &mut Backend<'_>,
        args: &[&str],
        result: &str,
        at: usize,
    ) -> Result<String> {
        let Some((symbol, held)) = &self.target else {
            return Ok(String::new());
        };
        let mut inputs = held.clone();
        inputs.extend(args.iter().map(|s| s.to_string()));
        b.calls.check(symbol, inputs, result, at)?;
        Ok(format!(".{symbol}"))
    }
    pub fn fold_step(&self, a: &str, b: &str) -> String {
        self.fold_step_returning(a, b, a)
    }
    pub fn fold_step_returning(&self, a: &str, b: &str, output: &str) -> String {
        if self.target.is_none() {
            format!(
                "  %partial = call {{ptr,ptr}} %fn(ptr %env, {a} %acc)\n  %apply = extractvalue {{ptr,ptr}} %partial, 0\n  %capture = extractvalue {{ptr,ptr}} %partial, 1\n  %result = call {output} %apply(ptr %capture, {b} %value)"
            )
        } else {
            format!(
                "  %result = call {output} {}{a} %acc, {b} %value)",
                self.prefix
            )
        }
    }
}

impl emit::Function<'_> {
    pub(super) fn specialize_callbacks(&mut self, b: &mut Backend<'_>) -> Result<()> {
        for plan in self.body.loop_callbacks(b.world, b.module) {
            let def = plan.definition;
            if self.adapters.slots.contains_key(&def.dst)
                || (0..def.args.len())
                    .any(|k| self.adapters.inputs.contains_key(&(def.dst, k, None)))
                || def
                    .args
                    .iter()
                    .any(|v| self.adapters.slots.contains_key(&v.reg()))
            {
                continue;
            }
            let cb = self.callback(b, def, plan.symbol, plan.remaining)?;
            self.types[def.dst] = Ty::Tuple(
                def.args
                    .iter()
                    .map(|v| self.types[v.reg()].clone())
                    .collect(),
            );
            self.repr[def.dst] = cb.repr.clone();
            self.callbacks.insert(def.dst, cb);
        }
        Ok(())
    }

    fn callback(
        &self,
        b: &mut Backend<'_>,
        def: &Instruction,
        name: &str,
        remaining: usize,
    ) -> Result<Callback> {
        let reads_all = matches!(&def.op, Op::Partial(c) if Op::Direct(c.clone()).borrows_inputs());
        let mut borrowed = if reads_all {
            (0..def.args.len()).collect()
        } else {
            b.borrows.captures(name, &def.args, &self.repr)
        };
        // A saturated array loop always supplies its current item last.
        // The accumulator of a fold remains a consuming argument.
        let item_index = def.args.len() + remaining - 1;
        let item = self.types[def.dst]
            .split(remaining)
            .0
            .pop()
            .ok_or_else(|| unsupported(def.at, "array loop callback has no item"))?;
        let borrows_item = (reads_all || b.borrows.read_only(name, item_index))
            && layout::ty(b.world, &item, def.at)?.contains("ptr");
        if borrows_item {
            borrowed.insert(item_index);
        }
        let key = match &def.op {
            Op::Closure(n) => {
                let mut solver = self.solver.clone();
                let signature = solver.resolve(&self.body.types[def.dst]);
                solver.unify(&b.module.bodies[n].signature, &signature, def.at)?;
                let visible = Ty::Tuple(
                    std::iter::once(signature.clone())
                        .chain(
                            def.args
                                .iter()
                                .map(|arg| solver.resolve(&self.body.types[arg.reg()])),
                        )
                        .collect(),
                );
                let instance = Instance {
                    borrowed: borrowed.clone(),
                    tables: self.tables.passing(&visible),
                    ..Instance::ordinary(n, &signature)
                };
                b.lift(instance, solver)
            }
            Op::Partial(c)
                if matches!(
                    b.world.names[name].origin,
                    Origin::Builtin | Origin::Constructor(_)
                ) =>
            {
                let signature =
                    self.tables
                        .abi(b.world, &self.solver.resolve(&c.signature), item_index + 1);
                b.wrapper(name, &signature, borrowed.clone(), def.at)?
            }
            Op::Partial(c) => {
                let signature = self.solver.resolve(&c.signature);
                let instance = Instance {
                    borrowed: borrowed.clone(),
                    tables: self.tables.passing(&signature),
                    ..Instance::ordinary(name, &signature)
                };
                b.request_with(instance, def.at)?
            }
            _ => unreachable!("only closures and partial applications can be loop callbacks"),
        };
        let held = def
            .args
            .iter()
            .map(|x| self.types[x.reg()].clone())
            .collect();
        Callback::direct(b, key, held, &borrowed, borrows_item, def.at)
    }
}
