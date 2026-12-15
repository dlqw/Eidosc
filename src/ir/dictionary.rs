//! Existential packages retain an ordered, typed method dictionary in IR.
//! Each slot fixes the first argument to the hidden receiver. Only an
//! unresolved constraint may defer implementation selection to specialization.
use super::*;
use crate::solve::{Solver, Subst};

#[derive(Clone, Debug)]
pub(crate) struct Dictionary {
    pub class: String,
    pub slots: Vec<Callee>,
}

impl Dictionary {
    pub(super) fn new(w: &World, class: &str, receiver: &Ty, at: usize) -> Result<Self> {
        let proto = w.dynamic(class, at)?;
        let subst = Subst::from([(Ty::name(&proto.param), receiver.clone())]);
        let slots = proto
            .methods
            .iter()
            .map(|(method, decl)| {
                let name = format!("{}{method}", proto.head.module);
                let signature = decl.signature.substitute(&subst);
                let evidence = if signature.dynamic_receiver(class) {
                    Evidence::Dynamic(class.into())
                } else if let Some(key) = w.method(&name, &signature) {
                    Evidence::Static(key)
                } else {
                    Evidence::Parameter(class.into())
                };
                Callee {
                    name,
                    signature,
                    evidence,
                }
            })
            .collect();
        Ok(Self {
            class: class.into(),
            slots,
        })
    }

    pub(crate) fn verify(
        &self,
        w: &World,
        object: &Ty,
        receiver: &Ty,
        solver: Option<&Solver>,
        at: usize,
    ) -> Result<()> {
        if *object != Ty::name("dyn").app(Ty::name(&self.class)) {
            return Err(invalid(at, "packed object and dictionary name disagree"));
        }
        let proto = w
            .dynamic(&self.class, at)
            .map_err(|e| invalid(at, e.message))?;
        if proto.methods.len() != self.slots.len() {
            return Err(invalid(at, "incomplete method dictionary"));
        }
        let target = solver.map_or_else(|| receiver.clone(), |s| s.resolve(receiver));
        let requirements = w
            .dictionary_requirements(&self.class, &target, at)
            .map_err(|e| invalid(at, e.message))?;
        for ((method, decl), slot) in proto.methods.iter().zip(&self.slots) {
            let name = format!("{}{method}", proto.head.module);
            if target != *object && !decl.requires.is_empty() {
                for (class, ty) in decl.for_receiver(&proto.param, &target).requires {
                    w.dictionary_requirements(&class, &ty, at)
                        .map_err(|e| invalid(at, e.message))?;
                }
            }
            let Ty::Fn(_, fx, out) = &decl.signature else {
                return Err(invalid(at, "method without receiver"));
            };
            let expected = receiver.clone().arrow((**fx).clone(), (**out).clone());
            if name != slot.name || expected != slot.signature {
                return Err(invalid(at, format!("invalid dictionary entry for {name}")));
            }
            // At a macro stage the instance header exists even when this
            // particular method is unavailable until a later stage. A pack
            // checks selection, while a call also needs the body arity.
            let specialized = target.clone().arrow((**fx).clone(), (**out).clone());
            let valid = match &slot.evidence {
                Evidence::Dynamic(class) => class == &self.class && object == receiver,
                Evidence::Static(key) => {
                    receiver != object && w.method(&name, &specialized).as_ref() == Some(key)
                }
                Evidence::Parameter(class) => {
                    class == &self.class
                        && receiver != object
                        && w.method(&name, &expected).is_none()
                        && (!requirements.is_empty()
                            || target == *object
                            || w.method(&name, &specialized).is_some())
                }
                Evidence::Ordinary => false,
            };
            if !valid {
                return Err(invalid(
                    at,
                    format!("invalid dictionary evidence for {name}"),
                ));
            }
        }
        Ok(())
    }
}
