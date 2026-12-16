//! A method has the receiver protocol as its first constraint. Additional
//! constraints belong to this operation, not to unrelated dictionary slots.
use super::*;

impl Method {
    pub(crate) fn for_receiver(&self, param: &str, receiver: &Ty) -> Self {
        // A nested forall can shadow the protocol parameter.
        let mut replace = |n: &str| {
            if n == param {
                receiver.clone()
            } else {
                Ty::name(n)
            }
        };
        Self {
            signature: self.signature.map_parameters(&mut replace),
            requires: self
                .requires
                .iter()
                .map(|(class, ty)| (class.clone(), ty.map_parameters(&mut replace)))
                .collect(),
        }
    }
}

impl World {
    pub(super) fn register_method(
        &mut self,
        proto: &Protocol,
        name: &str,
        method: &Method,
    ) -> Result<()> {
        let head = &proto.head;
        let mut bounds = vec![(head.path(), Ty::name(&proto.param))];
        bounds.extend(method.requires.iter().cloned());
        self.kind(&method.signature, &Kind::Type, &bounds, head.at)?;
        let mut solver = self.solver.isolated();
        let mut parameters = Subst::new();
        let variables = solver.named(&method.signature, &mut parameters).vars();
        for (class, target) in &method.requires {
            if !solver
                .named(target, &mut parameters)
                .vars()
                .is_subset(&variables)
            {
                return Err(Error::new(
                    "E303",
                    head.at,
                    format!("ambiguous method constraint {class}({target}) on {name}"),
                ));
            }
        }
        self.register(
            format!("{}{name}", head.module),
            Symbol {
                evidence: vec![],
                rows: Default::default(),
                ty: method.signature.clone(),
                bounds,
                arity: method.signature.split(usize::MAX).0.len(),
                module: head.module.clone(),
                public: head.public,
                origin: Origin::Method,
            },
            head.at,
        )
    }

    pub(super) fn insert_methods(&mut self, proto: &Protocol, inst: &Instance) -> Result<()> {
        // Instance and method parameters live in different scopes. For
        // example Pair(a) must not capture the input of map.
        let mut rename = |n: &str| match n.strip_prefix('!') {
            Some(row) => Ty::name(format!("!instance#{row}")),
            None => Ty::name(format!("instance#{n}")),
        };
        let target = inst.target.map_parameters(&mut rename);
        let prerequisites = inst
            .requires
            .iter()
            .map(|(class, t)| (class.clone(), t.map_parameters(&mut rename)))
            .collect::<Vec<_>>();
        for source in &inst.methods {
            let decl = proto
                .methods
                .get(&source.head.name)
                .ok_or_else(|| Error::new("E302", source.head.at, "unknown method"))?;
            let method = decl.for_receiver(&proto.param, &target);
            let mut f = source.clone();
            f.sig = Some(method.signature);
            f.requires = method.requires;
            f.requires.extend(prerequisites.iter().cloned());
            let key = format!("#{}:{}", self.instances.len(), f.head.name);
            self.insert_resolved_function(key, f)?;
        }
        Ok(())
    }

    // An explicit implementation annotation may restate the interface,
    // but cannot add a prerequisite that callers have not established.
    pub(super) fn check_method_annotations(&self) -> Result<()> {
        for (index, instance) in self.instances.iter().enumerate() {
            for source in &instance.methods {
                let Some(sig) = &source.sig else { continue };
                let h = &source.head;
                let implementation = &self.functions[&format!("#{index}:{}", h.name)];
                let ty = self.resolve_type(sig, &h.module, false, h.at)?;
                let mut requires = source.requires.clone();
                self.resolve_bounds(&mut requires, &h.module, false, h.at)?;
                self.kind(&ty, &Kind::Type, &requires, h.at)?;
                self.check_method_signature(implementation, &ty, &requires)?;
            }
        }
        Ok(())
    }
}
