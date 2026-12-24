use super::*;

pub(super) fn infer(
    world: &World,
    signature: &Ty,
    at: usize,
    obligations: impl IntoIterator<Item = Obligation>,
    declared: Vec<Bound>,
    explicit: bool,
    trace: Option<&mut cache::Trace>,
) -> Result<Vec<Bound>> {
    let mut resolver = Resolver {
        trace,
        world,
        at,
        active: Set::new(),
        solved: Set::new(),
        bounds: vec![],
    };
    for (name, ty) in declared {
        resolver.require_bound(name, world.solver.resolve(&ty), true)?;
    }
    let allowed = resolver.bounds.len();
    for obligation in obligations {
        let (name, ty) = obligation.bound;
        resolver
            .require(name, world.solver.resolve(&ty))
            .map_err(|mut err| {
                if let Some((site, origin)) = obligation.source {
                    err.at = site;
                    return err.traced(&origin);
                }
                err
            })?;
    }
    let parameters = signature.vars();
    let implied = resolver
        .bounds
        .iter()
        .take(if explicit {
            allowed
        } else {
            resolver.bounds.len()
        })
        .filter(|(class, _)| crate::numeric::sealed(class))
        .map(|(_, ty)| ty.clone())
        .collect::<Set<_>>();
    let scalar = resolver
        .bounds
        .iter()
        .take(if explicit {
            allowed
        } else {
            resolver.bounds.len()
        })
        .filter(|(class, _)| class == "#ScalarInteger")
        .map(|(_, ty)| ty.clone())
        .collect::<Set<_>>();
    let premises = resolver
        .bounds
        .iter()
        .take(if explicit {
            allowed
        } else {
            resolver.bounds.len()
        })
        .filter(|(name, _)| comparison::sealed(name))
        .cloned()
        .collect::<Vec<_>>();
    let mut bounds = Vec::new();
    for (i, bound) in resolver.bounds.into_iter().enumerate() {
        let (name, target) = &bound;
        if name == "Num" && implied.contains(target)
            || (name == "#Integer"
                || matches!(
                    name.as_str(),
                    comparison::ORDER | comparison::EQUALITY | comparison::FIELD
                ))
                && scalar.contains(target)
            || premises
                .iter()
                .any(|(class, ty)| ty == target && comparison::implies(class, name))
        {
            continue;
        }
        let name = crate::numeric::constraint_name(name);
        if !target.vars().is_subset(&parameters) {
            return Err(Error::new(
                "E303",
                at,
                format!("ambiguous {name}({target})"),
            ));
        }
        if explicit && i >= allowed {
            return Err(Error::new(
                "E303",
                at,
                format!("missing constraint {name}({target})"),
            ));
        }
        bounds.push(bound);
    }
    Ok(bounds)
}

struct Resolver<'a> {
    trace: Option<&'a mut cache::Trace>,
    world: &'a World,
    at: usize,
    active: Set<Bound>,
    solved: Set<Bound>,
    bounds: Vec<Bound>,
}

impl Resolver<'_> {
    fn require(&mut self, name: String, target: Ty) -> Result<()> {
        self.require_bound(name, target, false)
    }

    fn require_bound(&mut self, name: String, target: Ty, declared: bool) -> Result<()> {
        let key = (name, target);
        if self.solved.contains(&key) {
            return Ok(());
        }
        let (name, target) = &key;
        if self.active.len() >= 64
            || !target.within_resolution_budget()
            || !self.active.insert(key.clone())
        {
            return Err(Error::new(
                "E303",
                self.at,
                format!("cyclic constraint or resolution budget exceeded for {name}"),
            ));
        }
        if let Some(trace) = &mut self.trace
            && self.world.protocols.contains_key(name)
        {
            // Includes prerequisites reached through a concrete instance.
            trace.protocol(name);
        }
        if !self.world.protocols.contains_key(name)
            && name != "Num"
            && !crate::numeric::sealed(name)
            && !comparison::sealed(name)
        {
            return Err(Error::new(
                "E303",
                self.at,
                format!("unknown protocol {name}"),
            ));
        }
        if matches!(name.as_str(), "#Integer" | "#Floating") && target.root() == "Simd" {
            self.require(name.clone(), target.parts().1[0].clone())?;
        } else if matches!(target.parts().0, Ty::Var(_)) {
            self.bounds.push(key.clone());
        } else if comparison::sealed(name) {
            for (class, ty) in self.world.comparison(name, target, self.at)? {
                if class == *name && ty == *target {
                    // A changing recursive application of an unknown constructor
                    // is a premise, just like an abstract field.
                    self.bounds.push(key.clone());
                } else {
                    self.require(class, ty)?;
                }
            }
        } else if !builtin(name, target) {
            let prerequisites = self
                .world
                .instances
                .iter()
                .filter(|i| i.class == *name)
                .find_map(|instance| self.world.match_instance(instance, target));
            // A declared constraint on an open tuple can depend on a component
            // of the tuple. Resolve it once the caller supplies that type.
            if prerequisites.is_none()
                && declared
                && matches!(target, Ty::Tuple(_))
                && !target.vars().is_empty()
                && self.world.protocols.contains_key(name)
            {
                self.bounds.push(key.clone());
            } else {
                let prerequisites = prerequisites.ok_or_else(|| {
                    Error::new(
                        "E303",
                        self.at,
                        format!(
                            "no instance for {}({target})",
                            crate::numeric::constraint_name(name)
                        ),
                    )
                })?;
                for (class, ty) in prerequisites {
                    self.require(class, ty)?;
                }
            }
        }
        self.active.remove(&key);
        self.solved.insert(key);
        Ok(())
    }
}

fn builtin(name: &str, ty: &Ty) -> bool {
    match name {
        "#Integer" | "#ScalarInteger" => crate::numeric::Integer::domain(ty),
        "#Floating" => matches!(ty.root(), "f32" | "f64"),
        "Num" => crate::numeric::Integer::domain(ty) || matches!(ty.root(), "f32" | "f64" | "Simd"),
        "Functor" if ty.root() == "Array" => true,
        _ => ty.root() == "dyn" && ty.parts().1.first().is_some_and(|x| x.root() == name),
    }
}

impl World {
    /// Resolve concrete instance prerequisites again at an IR pack site.
    /// A generic local binding may still require caller-supplied evidence.
    pub(crate) fn dictionary_requirements(
        &self,
        class: &str,
        target: &Ty,
        at: usize,
    ) -> Result<Vec<Bound>> {
        infer(
            self,
            target,
            at,
            [(class.to_owned(), target.clone()).into()],
            Vec::new(),
            false,
            None,
        )
    }
}

impl World {
    pub(crate) fn check_method_signature(
        &self,
        implementation: &Function,
        declared: &Ty,
        requires: &[Bound],
    ) -> Result<()> {
        let canonical = |ty: &Ty, bounds: &[Bound]| {
            let mut solver = self.solver.isolated();
            let mut parameters = Subst::new();
            let signature = solver.named(ty, &mut parameters);
            let requirements = bounds
                .iter()
                .map(|(name, target)| (name.clone(), solver.named(target, &mut parameters)))
                .collect::<Vec<_>>();
            (signature, requirements)
        };
        let head = &implementation.head;
        let (expected, premises) = canonical(
            implementation.sig.as_ref().unwrap(),
            &implementation.requires,
        );
        let (given, extra) = canonical(declared, requires);
        if !expected.alpha_equivalent(&given) {
            return Err(Error::new(
                "E303",
                head.at,
                format!(
                    "signature of {} does not match the protocol method",
                    head.name
                ),
            ));
        }
        infer(
            self,
            &expected,
            head.at,
            extra.into_iter().map(Obligation::from),
            premises,
            true,
            None,
        )?;
        Ok(())
    }
}
