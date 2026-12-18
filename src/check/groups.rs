//! Online strongly connected components for inference. Edges are discovered
//! by lexical lookup, including names introduced by typed macros. A function
//! remains monomorphic until every body in its component has been checked.
use super::*;

#[derive(Default)]
pub(super) struct Groups {
    active: Map<String, usize>,
    stack: Vec<String>,
    roots: Vec<usize>,
    pending: Map<String, Definition>,
}

pub(super) struct Definition {
    pub function: Function,
    pub parameters: Subst,
    pub obligations: Vec<Obligation>,
    pub numbers: Vec<(Ty, String, usize)>,
    pub instances: local::Instances,
    pub quantified: Set<Ty>,
}

impl Groups {
    pub fn enter(&mut self, name: &str) {
        let index = self.stack.len();
        self.roots.push(index);
        self.stack.push(name.into());
        self.active.insert(name.into(), index);
    }

    pub fn recursive_use(&mut self, name: &str) -> bool {
        let Some(index) = self.active.get(name) else {
            return false;
        };
        while self.roots.last().is_some_and(|root| root > index) {
            self.roots.pop();
        }
        true
    }

    pub fn fixed(&self, w: &World) -> Set<Ty> {
        let start = *self.roots.last().expect("inference outside a definition");
        self.stack[start..]
            .iter()
            .flat_map(|name| w.solver.resolve(&w.names[name].ty).vars())
            .collect()
    }

    pub fn leave(&mut self, name: &str, def: Definition) -> Vec<(String, Definition)> {
        self.pending.insert(name.into(), def);
        let index = self.active[name];
        if self.roots.last() != Some(&index) {
            return vec![];
        }
        self.roots.pop();
        self.stack
            .drain(index..)
            .map(|key| {
                self.active.remove(&key);
                let def = self.pending.remove(&key).unwrap();
                (key, def)
            })
            .collect()
    }
}

impl Checker<'_> {
    /// A declared polymorphic signature is available before its body.
    /// Each reference receives a fresh instance, including calls made
    /// from an unannotated helper in the same recursive call graph.
    pub(super) fn declared_use(&mut self, key: &str, at: usize) -> Result<Option<Ty>> {
        let f = &self.w.functions[key];
        let Some(signature) = &f.sig else {
            return Ok(None);
        };
        if matches!(f.body, Body::Foreign) {
            return Ok(None);
        }
        let mut parameters = Subst::new();
        let ty = self.w.solver.named(signature, &mut parameters);
        if parameters.is_empty() {
            return Ok(None);
        }
        if !f.head.public && !f.head.module.is_empty() && f.head.module != self.module {
            return Err(Error::new("E401", at, format!("private name {key}")));
        }
        if let Some(trace) = &mut self.trace {
            trace.declaration(key, f, signature);
        }
        for (class, target) in &f.requires {
            self.obligations
                .push((class.clone(), self.w.solver.named(target, &mut parameters)).into());
        }
        Ok(Some(ty))
    }

    pub(super) fn complete(
        &mut self,
        name: &str,
        function: Function,
        parameters: Subst,
    ) -> Result<()> {
        let def = Definition {
            function,
            parameters,
            instances: std::mem::take(&mut self.instances),
            quantified: std::mem::take(&mut self.quantified),
            numbers: std::mem::take(&mut self.numbers),
            obligations: std::mem::take(&mut self.obligations),
        };
        let mut group = self.groups.leave(name, def);
        if group.is_empty() {
            return Ok(());
        }
        let mut obligations = vec![];
        for (key, item) in &mut group {
            self.numbers.append(&mut item.numbers);
            obligations.append(&mut item.obligations);
            obligations.extend(
                self.w.names[key]
                    .bounds
                    .iter()
                    .cloned()
                    .map(Obligation::from),
            );
        }
        self.default_numbers(0)?;
        let requirements = obligation::Requirements::collect(&self.w.solver, obligations);
        for (key, item) in group {
            item.publish(self.w, key, &requirements, self.trace.as_deref_mut())?;
        }
        Ok(())
    }
}

impl Definition {
    fn publish(
        mut self,
        w: &mut World,
        name: String,
        requirements: &obligation::Requirements,
        mut trace: Option<&mut cache::Trace>,
    ) -> Result<()> {
        let f = &mut self.function;
        let at = f.head.at;
        let solver = &w.solver;
        solver.ensure_generic(&self.parameters, at)?;
        let symbol = &w.names[&name];
        let ty = solver.resolve(&symbol.ty);
        let bounds = constraints::infer(
            w,
            &ty,
            at,
            requirements.located(),
            symbol.bounds.clone(),
            f.sig.is_some(),
            trace.as_deref_mut(),
        )?;
        if let Some(trace) = trace {
            trace.dynamic_types(&ty);
        }
        w.kind(&ty, &crate::kind::Kind::Type, &bounds, at)?;
        // An empty array needs an element type supplied by the function
        // signature or by one of its inputs. A fresh result alone is ambiguous.
        let known = if f.sig.is_some() {
            ty.vars()
        } else {
            Ty::Tuple(ty.split(symbol.arity).0).vars()
        };
        let unique = self.instances.unique(solver);
        let known = self.instances.contextual(solver, known);
        let mut quantified = ty.vars();
        for t in self.quantified {
            quantified.extend(solver.resolve(&t).vars());
        }
        let mut finalize = Finalize {
            warnings: vec![],
            world: w,
            unique,
            known,
            quantified,
            witnesses: Subst::new(),
        };
        if let Body::Arms(arms) = &mut f.body {
            for a in arms {
                for e in a.guard.iter_mut().chain([&mut a.body]) {
                    finalize.finish(e)?;
                    let file_library = matches!(f.head.source, Some(("stdlib/file.eidos", _)));
                    regions::verify(e, file_library)?;
                }
            }
        }
        if f.head.source.is_none() {
            w.warnings.extend(finalize.warnings);
        }
        let evidence = if f.sig.is_none() {
            requirements.evidence(w, &ty, at)?
        } else {
            vec![]
        };
        let sym = w.names.get_mut(&name).unwrap();
        sym.evidence = evidence;
        sym.rows = sym.rows.instantiate(solver, &Subst::new());
        sym.ty = ty;
        sym.bounds = bounds;
        w.functions.insert(name, self.function);
        Ok(())
    }
}
