//! A lifted body may see the target of a captured callback. Keep both
//! its ordinary parameter and the already evaluated fields available until
//! local calls have been resolved, then retain only actual operands.
use super::*;

#[derive(Default)]
pub(super) struct Known {
    pub captured: Map<Reg, Instruction>,
    pub local: Map<Reg, (Label, usize)>,
}

impl Known {
    pub fn contains(&self, r: &Reg) -> bool {
        self.local.contains_key(r) || self.captured.contains_key(r)
    }

    fn definition<'a>(&'a self, body: &'a FunctionIr, r: Reg) -> Option<&'a Instruction> {
        if let Some(&(block, index)) = self.local.get(&r) {
            Some(&body.blocks[block].code[index])
        } else {
            self.captured.get(&r)
        }
    }
}

#[derive(Default)]
pub(in crate::ir) struct Captures {
    names: Scope,
    fields: Map<Reg, Ty>,
    definitions: Vec<Instruction>,
}

impl Captures {
    pub(super) fn collect(parent: &Builder<'_>, e: &Expr, env: &Scope) -> Self {
        let mut plan = Self::default();
        let body = &parent.body;
        let closed = |r: Reg| {
            !body.schemes.contains(&r)
                && !body.types[r].quantified()
                && body.types[r].vars().is_empty()
        };
        for n in free_names(e) {
            let Some(&r) = env.get(&n) else { continue };
            plan.names.insert(n, r);
            plan.fields.insert(r, body.types[r].clone());
            if let Some(i) = parent.callbacks.definition(body, r)
                && closed(r)
                && i.args.iter().all(|arg| closed(arg.reg()))
            {
                for arg in &i.args {
                    let v = arg.reg();
                    plan.fields
                        .entry(v)
                        .or_insert_with(|| body.types[v].clone());
                }
                plan.definitions.push(i.clone());
            }
        }
        plan
    }

    pub(super) fn open(self, child: &mut Builder<'_>) -> (Scope, Vec<Reg>) {
        let mut actuals = Vec::new();
        let mut slots = Map::new();
        for (outer, ty) in self.fields {
            actuals.push(outer);
            slots.insert(outer, child.param(0, ty));
        }
        for mut def in self.definitions {
            def.dst = slots[&def.dst];
            for arg in &mut def.args {
                *arg = Take(slots[&arg.reg()]);
            }
            // This is evidence for a parameter, never an instruction to
            // allocate a second closure when the callback escapes.
            child.callbacks.captured.insert(def.dst, def);
        }
        let env = self
            .names
            .into_iter()
            .map(|(name, r)| (name, slots[&r]))
            .collect();
        (env, actuals)
    }
}

impl Builder<'_> {
    pub(super) fn forward_loop_fields(&mut self, actuals: &mut Vec<Reg>) {
        let definitions = &self.callbacks.captured;
        let body = &mut self.body;
        // A parameter used inside another forwarded environment must keep
        // its original representation, even if its other uses are loops.
        let held = definitions
            .values()
            .flat_map(|i| &i.args)
            .map(|arg| arg.reg())
            .collect::<Set<_>>();
        let forwarded = body
            .loop_callbacks_from(
                self.w,
                self.module,
                definitions.values().filter(|i| !held.contains(&i.dst)),
            )
            .into_iter()
            .map(|p| p.definition.dst)
            .collect::<Set<_>>();
        if !forwarded.is_empty() {
            // Make the by-value environment explicit before scheduling.
            // Only already evaluated fields are read in this prologue.
            let entry = &mut body.blocks[0].code;
            entry.splice(..0, forwarded.iter().map(|r| definitions[r].clone()));
            body.bindings = std::mem::take(&mut body.bindings)
                .into_iter()
                .map(|((block, pos), vars)| {
                    let offset = if block == 0 { forwarded.len() } else { 0 };
                    ((block, pos + offset), vars)
                })
                .collect();
        }
        prune(body, actuals, &forwarded);
    }
}

fn prune(body: &mut FunctionIr, actuals: &mut Vec<Reg>, forwarded: &Set<Reg>) {
    let mut used = Set::new();
    for b in &body.blocks {
        used.extend(b.code.iter().flat_map(|i| &i.args).map(|v| v.reg()));
        if let End::Branch(_, v, ..) | End::Return(v) = b.end {
            used.insert(v.reg());
        }
        used.extend(
            b.end
                .successors()
                .flat_map(|edge| &edge.args)
                .map(|v| v.reg()),
        );
    }
    let entry = &mut body.blocks[0].params;
    let inputs = entry.split_off(actuals.len());
    let mut removed = Set::new();
    for (param, arg) in std::mem::take(entry)
        .into_iter()
        .zip(std::mem::take(actuals))
    {
        if forwarded.contains(&param) {
            // The entry instruction now defines this register.
            continue;
        } else if used.contains(&param) {
            entry.push(param);
            actuals.push(arg);
        } else {
            body.schemes.remove(&param);
            removed.insert(param);
        }
    }
    entry.extend(inputs);
    if !removed.is_empty() {
        for bindings in body.bindings.values_mut() {
            bindings.retain(|b| !removed.contains(&b.reg));
        }
    }
}
