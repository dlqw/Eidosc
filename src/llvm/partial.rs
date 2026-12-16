//! Partial applications can themselves produce a generalized function.
//! Stop at each such prefix. Accumulate arguments once, then distribute
//! their ownership to the requested unary entries. Only a fully saturated
//! entry can call the body, including for multi-parameter lambdas.
use super::*;

enum Target {
    Lambda(String),
    Global(String),
    ArrayMap,
    Dispatch(String),
}

pub(super) struct Plan<'a> {
    target: Target,
    signature: Ty,
    tables: &'a poly::Tables,
    solver: Solver,
    left: usize,
    at: usize,
}

impl<'a> Plan<'a> {
    pub fn resolve(
        b: &mut Backend<'_>,
        i: &Instruction,
        ty: &Ty,
        tables: &'a poly::Tables,
        solver: Solver,
    ) -> Result<Self> {
        let at = i.at;
        let (target, signature, left) = match &i.op {
            Op::Closure(n) => (
                Target::Lambda(n.clone()),
                ty.clone(),
                b.module.bodies[n].arity,
            ),
            Op::Partial(c) | Op::Direct(c) => {
                let sig = solver.resolve(&c.signature);
                let (target, arity) = match b.resolve_call(c, &sig, at)? {
                    dynamic::Target::Symbol(n) => {
                        let s = b.world.names.get(&n).ok_or_else(|| unsupported(at, &n))?;
                        (Target::Global(n), s.arity)
                    }
                    dynamic::Target::ArrayMap => (Target::ArrayMap, 2),
                    dynamic::Target::Dispatch(name) => (Target::Dispatch(name), 1),
                };
                let left = arity
                    .checked_sub(i.args.len())
                    .filter(|&n| n > 0)
                    .ok_or_else(|| unsupported(at, "invalid partial application arity"))?;
                (target, sig, left)
            }
            _ => unreachable!(),
        };
        Ok(Self {
            target,
            signature,
            tables,
            solver,
            left,
            at,
        })
    }

    fn target(
        &self,
        b: &mut Backend<'_>,
        solver: &Solver,
        layouts: &poly::Tables,
    ) -> Result<String> {
        let sig = solver.resolve(&self.signature);
        let tables = layouts.passing(&sig);
        match &self.target {
            Target::Lambda(n) => {
                // A bare captured function is projected at the call site.
                // A product is transferred whole, including all its slots.
                let body = &b.module.bodies[n];
                let params = &body.blocks[0].params;
                let mut visible = vec![sig.clone()];
                for &r in &params[..params.len() - body.arity] {
                    let ty = solver.resolve(&body.types[r]);
                    if !matches!(ty, Ty::Fn(..) | Ty::Forall(..)) {
                        visible.push(ty);
                    }
                }
                let tables = layouts.passing(&Ty::Tuple(visible));
                Ok(b.lift_with(n, &sig, solver.clone(), tables))
            }
            Target::Dispatch(name) => Ok(name.clone()),
            Target::ArrayMap => b.array_map(&layouts.abi(b.world, &sig, 2), self.at),
            Target::Global(n) => {
                let s = &b.world.names[n];
                match s.origin {
                    Origin::Function | Origin::Foreign => b.request_with(
                        Instance {
                            tables,
                            ..Instance::ordinary(n, &sig)
                        },
                        self.at,
                    ),
                    Origin::Builtin | Origin::Constructor(_) => {
                        b.wrapper(n, &layouts.abi(b.world, &sig, s.arity), Set::new(), self.at)
                    }
                    Origin::Method => Err(unsupported(self.at, "unresolved method value")),
                }
            }
        }
    }

    pub fn entry(&self, b: &mut Backend<'_>, held: &[Ty], ty: &Ty) -> Result<String> {
        // A quantified argument provided before saturation travels with
        // the closure. Its consuming entry may vary at each later use.
        let mut logical = held.to_vec();
        if !matches!(self.target, Target::Lambda(_)) {
            for (slot, t) in logical.iter_mut().zip(self.signature.split(held.len()).0) {
                if matches!(t, Ty::Forall(..)) {
                    *slot = t;
                }
            }
        }
        self.resume(b, &logical, ty, self.left, &self.solver, self.tables)
    }

    fn resume(
        &self,
        b: &mut Backend<'_>,
        held: &[Ty],
        ty: &Ty,
        left: usize,
        solver: &Solver,
        layouts: &poly::Tables,
    ) -> Result<String> {
        let mut rest = ty;
        for prefix in 1..left {
            let Ty::Fn(_, _, out) = rest else {
                return Err(unsupported(self.at, "invalid partial signature"));
            };
            rest = out;
            if let Some(slots) = layouts.result(rest) {
                let mut saved = held.to_vec();
                saved.extend(
                    ty.split(prefix)
                        .0
                        .iter()
                        .map(|t| layouts.physical(b.world, t)),
                );
                let mut entries = Vec::with_capacity(slots.len());
                for slot in slots {
                    let mut inner = solver.clone();
                    let (logical, suffix) = crate::representation::logical_entry(rest, slot);
                    inner.accept(&logical, rest, self.at)?;
                    let nested = layouts.with_suffix(&inner, suffix);
                    entries.push(crate::recurse(|| {
                        self.resume(
                            b,
                            &saved,
                            &inner.resolve(&logical),
                            left - prefix,
                            &inner,
                            &nested,
                        )
                    })?);
                }
                let physical = saved.iter().map(|t| b.rank.input(t)).collect::<Vec<_>>();
                let key = b.partial_table(&physical, &entries, slots, self.at)?;
                let abi = Ty::fun(
                    physical[held.len()..].iter().cloned(),
                    layouts.physical(b.world, rest),
                );
                return b.adapter(&key, &physical[..held.len()], &abi, prefix, self.at);
            }
        }
        let key = self.target(b, solver, layouts)?;
        b.ranked_adapter(&key, held, &layouts.abi(b.world, ty, left), left, self.at)
    }
}

impl Backend<'_> {
    fn partial_table(
        &mut self,
        saved: &[Ty],
        entries: &[String],
        slots: &[Ty],
        at: usize,
    ) -> Result<String> {
        let name = self.lifted_name();
        let inputs = saved
            .iter()
            .map(|t| layout::ty(self.world, t, at))
            .collect::<Result<Vec<_>>>()?;
        let values = (0..inputs.len())
            .map(|i| format!("%v{i}"))
            .collect::<Vec<_>>();
        let params = inputs
            .iter()
            .zip(&values)
            .map(|(t, v)| format!("{t} {v}"))
            .collect::<Vec<_>>();
        let result = layout::ty(self.world, &Ty::adapter_table(slots.to_vec()), at)?;
        self.calls.check(&name, inputs, &result, at)?;
        let mut code = format!(
            "define internal {result} @{name}({}) {{\n",
            params.join(", ")
        );
        let mut table = "zeroinitializer".to_owned();
        if entries.is_empty() {
            for (t, v) in saved.iter().zip(&values) {
                self.reference(&mut code, t, v, false, at)?;
            }
        }
        for (k, entry) in entries.iter().enumerate() {
            if k + 1 < entries.len() {
                for (t, v) in saved.iter().zip(&values) {
                    self.reference(&mut code, t, v, true, at)?;
                }
            }
            let closure =
                self.capture(&mut code, entry, saved, &values, &format!("item{k}"), at)?;
            writeln!(code,"  %closure{k} = {closure}\n  %table{k} = insertvalue {result} {table}, {{ptr, ptr}} %closure{k}, {k}").unwrap();
            table = format!("%table{k}");
        }
        writeln!(code, "  ret {result} {table}\n}}").unwrap();
        self.output.push_str(&code);
        Ok(name)
    }
}
