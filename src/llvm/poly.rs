//! Lower the per-call adapter sets computed on typed IR.
use super::*;

/// Within one specialization all occurrences of the same open arrow
/// share the same type variables. An array, tuple, projection or SSA join
/// must carry the same table as its source, even if it never calls it.
/// Closed arrows and explicit forall arguments retain per-use layouts.
#[derive(Default, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Tables(pub(super) Map<Ty, Vec<Ty>>);

impl Tables {
    pub fn with_suffix(
        &self,
        s: &Solver,
        suffix: Option<(Ty, Vec<Ty>)>,
    ) -> std::borrow::Cow<'_, Self> {
        let mut tables = std::borrow::Cow::Borrowed(self);
        if let Some((key, slots)) = suffix {
            tables.to_mut().0.insert(s.resolve(&key), slots);
        }
        tables
    }
    pub fn result(&self, t: &Ty) -> Option<&[Ty]> {
        self.0.get(t).map(Vec::as_slice)
    }

    pub fn bind(&mut self, types: &[Ty], adapters: &Adapters, body: &FunctionIr) -> Result<()> {
        self.0.extend(adapters.layouts.clone());
        for (&r, entries) in &adapters.slots {
            let t = &types[r];
            if !matches!(t, Ty::Fn(..)) || t.vars().is_empty() {
                continue;
            }
            if self.0.entry(t.clone()).or_insert_with(|| entries.clone()) != entries {
                return Err(unsupported(
                    body.at,
                    "inconsistent adapter table across value aliases",
                ));
            }
        }
        Ok(())
    }

    /// Keep unrelated local specializations out of the worker cache key.
    pub fn passing(&self, signature: &Ty) -> Self {
        let vars = signature.vars();
        Self(
            self.0
                .iter()
                .filter(|(t, _)| signature.contains(t) || t.vars().is_subset(&vars))
                .map(|(t, slots)| (t.clone(), slots.clone()))
                .collect(),
        )
    }
    pub fn physical(&self, w: &LayoutContext<'_>, ty: &Ty) -> Ty {
        crate::representation::physical(w, ty, &self.0)
    }
    /// Unlike a formal parameter, a universal result must have the
    /// same representation for direct and indirect callers.
    pub fn output(&self, w: &LayoutContext<'_>, ty: &Ty) -> Ty {
        if let Ty::Forall(..) = ty
            && let Some(layouts) = &w.field_layouts
        {
            Ty::adapter_table(layouts.slots(ty).to_vec())
        } else {
            self.physical(w, ty)
        }
    }
    /// A callable entry keeps each arrow up to saturation. Only the
    /// argument values and the returned value acquire physical layouts.
    pub fn abi(&self, w: &LayoutContext<'_>, sig: &Ty, arity: usize) -> Ty {
        if arity > 0
            && let Ty::Fn(arg, e, out) = sig
        {
            self.physical(w, arg)
                .arrow((**e).clone(), self.abi(w, out, arity - 1))
        } else {
            self.output(w, sig)
        }
    }
}

pub(super) struct TableValue<'a> {
    pub slots: &'a [Ty],
    pub repr: &'a str,
    pub reg: Reg,
    pub at: usize,
}
impl TableValue<'_> {
    fn project(
        &self,
        world: &LayoutContext<'_>,
        code: &mut String,
        wanted: &[Ty],
        repr: &str,
        id: &str,
    ) -> Result<String> {
        let mut value = "zeroinitializer".to_owned();
        let r = self.reg;
        for (k, t) in wanted.iter().enumerate() {
            let source = self
                .slots
                .iter()
                .position(|x| x == t)
                .ok_or_else(|| unsupported(self.at, "unknown instantiation"))?;
            writeln!(code,"  %{id}.item{k} = extractvalue {} %r{r}, {source}\n  %{id}.table{k} = insertvalue {repr} {value}, {} %{id}.item{k}, {k}",self.repr,layout::ty(world,t,self.at)?).unwrap();
            value = format!("%{id}.table{k}");
        }
        Ok(value)
    }

    /// The caller transferred ownership. Move the requested entries and
    /// release exactly those references not forwarded by the adapter.
    pub fn transfer(
        &self,
        b: &mut Backend<'_>,
        code: &mut String,
        wanted: &[Ty],
        repr: &str,
        id: &str,
    ) -> Result<String> {
        if self.slots == wanted {
            return Ok(format!("%r{}", self.reg));
        }
        let value = self.project(b.world, code, wanted, repr, id)?;
        self.balance(b, code, wanted, id)?;
        Ok(value)
    }

    // project() chooses the first matching source slot for each request.
    // Count uses by index so repeated requests never share an uncounted edge.
    fn balance(
        &self,
        b: &mut Backend<'_>,
        code: &mut String,
        wanted: &[Ty],
        id: &str,
    ) -> Result<()> {
        let mut uses = vec![0usize; self.slots.len()];
        for ty in wanted {
            let slot = self
                .slots
                .iter()
                .position(|t| t == ty)
                .ok_or_else(|| unsupported(self.at, "unknown instantiation"))?;
            uses[slot] += 1;
        }
        for (k, n) in uses.into_iter().enumerate().filter(|(_, n)| *n != 1) {
            let value = format!("%{id}.adjust{k}");
            writeln!(
                code,
                "  {value} = extractvalue {} %r{}, {k}",
                self.repr, self.reg
            )
            .unwrap();
            for _ in 0..n.abs_diff(1) {
                b.reference(code, &self.slots[k], &value, n > 1, self.at)?;
            }
        }
        Ok(())
    }
}
impl emit::Function<'_> {
    pub(super) fn instantiate(&mut self, b: &mut Backend<'_>, i: &Instruction) -> Result<String> {
        let r = i.args[0].reg();
        let table = TableValue {
            slots: &self.adapters.slots[&r],
            repr: &self.repr[r],
            reg: r,
            at: i.at,
        };
        let id = format!("inst{}", i.dst);
        let take = matches!(i.args[0], Operand::Take(_)) && !self.borrowed.contains(&r);
        if take {
            self.transfers.instances.insert(i.dst);
        }
        if let Some(wanted) = self.adapters.slots.get(&i.dst) {
            let repr = &self.repr[i.dst];
            let value = if take {
                table.transfer(b, &mut self.code, wanted, repr, &id)?
            } else {
                table.project(b.world, &mut self.code, wanted, repr, &id)?
            };
            return Ok(format!("freeze {repr} {value}"));
        }
        let wanted = crate::representation::entry(b.world, &self.types[i.dst], &self.tables.0);
        let slot = table
            .slots
            .iter()
            .position(|t| t == &wanted)
            .ok_or_else(|| unsupported(i.at, "unknown instantiation"))?;
        if take {
            table.balance(b, &mut self.code, &[wanted], &id)?;
        }
        Ok(format!("extractvalue {} %r{r}, {slot}", self.repr[r]))
    }

    /// Argument ownership was already transferred by before(). Forward
    /// the demanded entries and discharge the remaining ones exactly once.
    pub(super) fn argument(
        &mut self,
        b: &mut Backend<'_>,
        i: &Instruction,
        index: usize,
        closure: Option<&Ty>,
        id: &str,
    ) -> Result<(Ty, String)> {
        let r = i.args[index].reg();
        let Some(wanted) = self
            .adapters
            .inputs
            .get(&(i.dst, index, closure.cloned()))
            .cloned()
            .filter(|v| *v != self.adapters.slots[&r])
        else {
            return Ok((self.types[r].clone(), format!("%r{r}")));
        };
        let ty = Ty::adapter_table(wanted.clone());
        let repr = layout::ty(b.world, &ty, i.at)?;
        let table = TableValue {
            slots: &self.adapters.slots[&r],
            repr: &self.repr[r],
            reg: r,
            at: i.at,
        };
        let value = table.transfer(b, &mut self.code, &wanted, &repr, id)?;
        Ok((ty, value))
    }
    pub(super) fn function_value(
        &mut self,
        b: &mut Backend<'_>,
        i: &Instruction,
    ) -> Result<String> {
        let d = i.dst;
        let Some(slots) = self.adapters.slots.get(&d).cloned() else {
            let t = self.types[d].clone();
            return self.closure(b, i, &t, &format!("c{d}"));
        };
        let mut table = "zeroinitializer".to_owned();
        if slots.is_empty() {
            for arg in &i.args {
                self.rc(b, arg.reg(), false)?
            }
        }
        for (id, t) in slots.iter().enumerate() {
            if id + 1 < slots.len() {
                for arg in &i.args {
                    self.rc(b, arg.reg(), true)?
                }
            }
            let value = self.closure(b, i, t, &format!("c{d}.slot{id}"))?;
            writeln!(self.code,"  %slot{d}.{id} = {value}\n  %dict{d}.{id} = insertvalue {} {table}, {{ptr, ptr}} %slot{d}.{id}, {id}",self.repr[d]).unwrap();
            table = format!("%dict{d}.{id}");
        }
        Ok(format!("freeze {} {table}", self.repr[d]))
    }
}
