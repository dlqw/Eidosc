//! The Rust source backend passes an ordinary tuple at a quantified
//! boundary. All first-class values with the same parameter type must
//! have the same tuple type, including when the parameter is unused.
use super::*;
use crate::ir::{Adapters, FunctionIr, Op};
use crate::solve::Solver;

impl Native<'_> {
    /// The representation of a quantified field is a tuple, but source
    /// programs observe one value (or one opaque function).
    pub(super) fn debug_variant(
        &mut self,
        out: &mut String,
        tag: &str,
        fields: &[Ty],
        at: usize,
    ) -> Result<()> {
        let names = join((0..fields.len()).map(|k| format!("x{k}")));
        write!(out, "Self::{tag}({names})=>f.debug_tuple({tag:?})").unwrap();
        for (k, field) in fields.iter().enumerate() {
            if let Ty::Forall(_, body) = field {
                if matches!(**body, Ty::Fn(..)) {
                    out.push_str(".field(&format_args!(\"<function>\"))");
                    continue;
                }
                if let Some(witness) = self.rank.display_witness(self.w, field, at)? {
                    self.rank.require(field, &[witness], at)?;
                }
                write!(out, ".field(&x{k}.0)").unwrap();
            } else {
                write!(out, ".field(x{k})").unwrap();
            }
        }
        out.push_str(".finish(),");
        Ok(())
    }

    pub(super) fn prepare_layouts(
        &mut self,
        body: &FunctionIr,
        solver: &Solver,
        params: &[Ty],
    ) -> Result<()> {
        let quantified = params.iter().any(|t| matches!(t, Ty::Forall(..)));
        let mut packages = body
            .blocks
            .iter()
            .flat_map(|b| &b.code)
            .filter(|i| matches!(i.op, Op::Quantify))
            .peekable();
        if !quantified
            && packages.peek().is_none()
            && body.schemes.is_empty()
            && self.layouts.is_empty()
        {
            return Ok(());
        }
        let facts = Adapters::infer(
            self.w,
            self.ir,
            body,
            solver,
            self.layouts
                .get(&solver.resolve(&body.result))
                .map(Vec::as_slice),
            &self.layouts,
            &self.rank,
        )?;
        self.layouts = facts.layouts;
        for (&r, t) in body.blocks[0].params.iter().zip(params) {
            if matches!(t, Ty::Forall(..)) {
                self.rank.require(t, &facts.slots[&r], body.at)?;
            }
        }
        for i in packages {
            let from = solver.resolve(&body.types[i.args[0].reg()]);
            let parameter = solver.resolve(&body.types[i.dst]);
            if matches!(from, Ty::Fn(..) | Ty::Forall(..)) {
                continue;
            }
            Self::require_data(
                self.ir,
                self.w,
                &mut self.layouts,
                &from,
                self.rank.slots(&parameter),
                i.at,
            )?;
        }
        Ok(())
    }

    fn require_data(
        ir: &crate::ir::Module,
        w: &crate::representation::LayoutContext<'_>,
        layouts: &mut Map<Ty, Vec<Ty>>,
        from: &Ty,
        slots: &[Ty],
        at: usize,
    ) -> Result<()> {
        for slot in slots {
            for (arrow, target) in ir.instance_shape(w, from, slot, at)?.arrows {
                let entries = layouts.entry(arrow).or_default();
                if let Err(k) = entries.binary_search(&target) {
                    entries.insert(k, target);
                }
            }
        }
        Ok(())
    }

    pub(super) fn project_parameter(
        &mut self,
        source: &Ty,
        ty: &Ty,
        id: &str,
        at: usize,
    ) -> Result<String> {
        // Inline closures have no independent emission job. Account for
        // their projections here so the next pass packages every required
        // specialization, including one seen after its producer.
        let select = |entries: &[Ty], t: &Ty| {
            entries
                .binary_search(t)
                .map(|k| format!("({id}.{k}).clone()"))
                .map_err(|_| Error::new("E600", at, format!("missing quantified entry for {t}")))
        };
        if let Some(slots) = self.layouts.get(ty) {
            self.rank.require(source, slots, at)?;
            let entries = self.rank.slots(source);
            return Ok(tuple(
                slots
                    .iter()
                    .map(|t| select(entries, t))
                    .collect::<Result<Vec<_>>>()?,
            ));
        }
        let entry = crate::representation::entry(self.w, ty, &self.layouts);
        self.rank
            .require(source, std::slice::from_ref(&entry), at)?;
        select(self.rank.slots(source), &entry)
    }

    pub(super) fn call_args(&mut self, ty: &Ty, args: &[Expr], env: &Env) -> Result<Vec<String>> {
        let inputs = ty.split(args.len()).0;
        args.iter()
            .enumerate()
            .map(|(i, x)| {
                let mut scope = env.before(&args[i + 1..]);
                if let Some(t @ Ty::Forall(..)) = inputs.get(i) {
                    self.package(t, x, &mut scope)
                } else {
                    self.expr(x, &mut scope)
                }
            })
            .collect()
    }

    pub(super) fn function_table(&mut self, x: &Expr, slots: &[Ty], env: &Env) -> Result<String> {
        let fields = slots
            .iter()
            .map(|slot| self.function_entry(x, slot, env))
            .collect::<Result<Vec<_>>>()?;
        Ok(tuple(fields))
    }

    fn function_entry(&mut self, x: &Expr, slot: &Ty, env: &Env) -> Result<String> {
        let (logical, suffix) = crate::representation::logical_entry(&x.ty, slot);
        let mut solver = self.w.solver.isolated();
        solver.accept(&logical, &x.ty, x.at)?;
        let mut item = x.clone();
        specialize(&mut item, &solver)?;
        // The table of a projected local is indexed by the caller's
        // allowed effects, even if this implementation uses fewer.
        if let Node::Var(n) = &item.node
            && env.schemes.contains_key(n)
        {
            item.ty = logical;
        }
        let mut local = env.clone();
        local.last.clear();
        let Some((rest, entries)) = suffix else {
            return self.expr(&item, &mut local);
        };
        let (prefix, table) = slot.split(usize::MAX);
        let arity = match &item.node {
            Node::Var(n) => self.w.names.get(n).map_or(0, |s| s.arity),
            Node::Lambda(a) => a[0].args.len(),
            _ => 0,
        };
        if prefix.len() >= arity {
            // A saturated producer must run once, even when the caller
            // needs several projections of its result.
            let saved = self.layouts.clone();
            self.layouts.remove(&item.ty);
            self.layouts.insert(solver.resolve(&rest), entries);
            let result = self.expr(&item, &mut local);
            self.layouts = saved;
            return result;
        }
        // These calls cannot execute the body. Evaluate each prefix
        // argument once, then pass it to each concrete partial closure.
        let names: Vec<_> = prefix.iter().map(|_| self.fresh()).collect();
        let mut captures = vec![];
        let mut values = vec![];
        for entry in entries {
            let specialized = slot.substitute(&Subst::from([(table.clone(), entry)]));
            let id = self.fresh();
            let expr = self.function_entry(&item, &specialized, &local)?;
            captures.push((id.clone(), expr));
            values.push(
                names
                    .iter()
                    .fold(id, |f, arg| format!("({f}).call({arg}.clone())")),
            );
        }
        Ok(self.curry(&prefix, &names, captures, tuple(values)))
    }

    pub(super) fn tuple_field(&mut self, t: &Ty, value: String, at: usize) -> Result<String> {
        let Ty::Forall(_, body) = t else {
            return Ok(value);
        };
        let display = if matches!(**body, Ty::Fn(..)) {
            "f.write_str(\"<function>\")"
        } else {
            if let Some(witness) = self.rank.display_witness(self.w, t, at)? {
                self.rank.require(t, &[witness], at)?;
            }
            "fmt::Debug::fmt(&v.0,f)"
        };
        let repr = self.rust_ty(t);
        Ok(format!("PolyField({value},|v:&{repr},f|{display})"))
    }

    pub(super) fn tuple_items(&mut self, fields: &[Ty], xs: &[Expr], env: &Env) -> Result<String> {
        let mut items = Vec::with_capacity(fields.len());
        for (index, (x, t)) in xs.iter().zip(fields).enumerate() {
            let mut scope = env.before(&xs[index + 1..]);
            let item = if matches!(t, Ty::Forall(..)) {
                let value = self.package(t, x, &mut scope)?;
                self.tuple_field(t, value, x.at)?
            } else {
                self.expr(x, &mut scope)?
            };
            items.push(item);
        }
        Ok(self.tuple_value(items))
    }

    pub(super) fn package(&mut self, t: &Ty, x: &Expr, env: &mut Env) -> Result<String> {
        if t.alpha_equivalent(&x.ty) {
            return self.expr(x, env);
        }
        let slots = self.rank.slots(t).to_vec();
        if let Node::Var(n) = &x.node
            && let Some(source @ Ty::Forall(..)) = env.schemes.get(n)
        {
            let values = slots
                .iter()
                .map(|slot| self.project_parameter(source, slot, &env.values[n], x.at))
                .collect::<Result<Vec<_>>>()?;
            return Ok(tuple(values));
        }
        if matches!(x.ty, Ty::Fn(..)) && matches!(x.node, Node::Var(_) | Node::Lambda(_)) {
            return self.function_table(x, &slots, env);
        }
        // A lambda is emitted inline by this backend and may introduce
        // quantified arguments not present in the enclosing IR frame.
        Self::require_data(self.ir, self.w, &mut self.layouts, &x.ty, &slots, x.at)?;
        let value = self.expr(x, env)?;
        let from = self.rust_ty(&x.ty);
        let name = self.fresh();
        let mut fields = vec![];
        for slot in slots {
            let convert = self.conversion(&x.ty, &slot, x.at)?;
            fields.push(format!("{convert}(&{name})"));
        }
        Ok(format!("{{let {name}:{from}={value};{}}}", tuple(fields)))
    }
}
