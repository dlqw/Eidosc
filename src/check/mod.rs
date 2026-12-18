mod cache;
pub(crate) use cache::Cache;
mod constraints;
mod contracts;
mod expression;
mod groups;
mod local;
mod obligation;
pub(crate) use obligation::Obligation;
mod patterns;
mod regions;
mod typed;
use crate::expand::Expander;
use crate::{ast::*, solve::*, types::Ty, world::*};
use std::collections::{BTreeMap as Map, BTreeSet as Set};

#[derive(Clone, Default)]
struct Scope {
    macro_depth: usize,
    locals: Map<String, Local>,
    output: Option<Ty>,
    ffi: bool,
    guard: bool,
}
#[derive(Clone)]
struct Local {
    ty: Ty,
    parameters: Set<Ty>,
    bounds: Vec<Obligation>,
    rows: crate::effects::Application,
}
impl Local {
    fn mono(ty: Ty) -> Self {
        Self {
            ty,
            parameters: Set::new(),
            bounds: vec![],
            rows: Default::default(),
        }
    }
}
struct Checker<'a> {
    definition: &'a str,
    parameters: Subst,
    groups: &'a mut groups::Groups,
    trace: Option<&'a mut cache::Trace>,
    macros: Option<&'a mut Expander>,
    w: &'a mut World,
    module: String,
    obligations: Vec<Obligation>,
    effects: Vec<Ty>,
    numbers: Vec<(Ty, String, usize)>,
    instances: local::Instances,
    quantified: Set<Ty>,
}
impl World {
    pub fn check_with(
        self,
        macros: Option<&mut Expander>,
        cache: Option<&mut Cache>,
    ) -> Result<Self> {
        self.infer_with(macros, cache)?.finish_check()
    }
    pub(crate) fn infer_with(
        mut self,
        mut macros: Option<&mut Expander>,
        cache: Option<&mut Cache>,
    ) -> Result<Self> {
        if let Some(cache) = cache {
            cache.infer(&mut self, macros)?;
        } else {
            for name in self.functions.keys().cloned().collect::<Vec<_>>() {
                self.infer_fn(&name, macros.as_deref_mut(), None)?
            }
        }
        Ok(self)
    }
    pub(crate) fn finish_check(mut self) -> Result<Self> {
        crate::eval::constants(&mut self)?;
        crate::optimize::optimize(&mut self)?;
        self.contracts()?;
        Ok(self)
    }
    fn infer_fn(
        &mut self,
        name: &str,
        macros: Option<&mut Expander>,
        trace: Option<&mut cache::Trace>,
    ) -> Result<()> {
        self.infer_definition(name, macros, trace, &mut groups::Groups::default())
    }
    fn infer_definition(
        &mut self,
        name: &str,
        macros: Option<&mut Expander>,
        mut trace: Option<&mut cache::Trace>,
        groups: &mut groups::Groups,
    ) -> Result<()> {
        if let Some(trace) = &mut trace {
            trace.observe(self, name);
        }
        if self.names.contains_key(name) {
            return Ok(());
        }
        groups.enter(name);
        let mut f = self.functions[name].clone();
        let at = f.head.at;
        let mut vars = Subst::new();
        let (arity, origin) = match &f.body {
            Body::Foreign => (
                f.sig.as_ref().unwrap().split(usize::MAX).0.len(),
                Origin::Foreign,
            ),
            Body::Arms(a) => (a[0].args.len(), Origin::Function),
            Body::Macro(_) => unreachable!(),
        };
        let ty = match &f.sig {
            Some(t) => self.solver.named(t, &mut vars),
            None => {
                let mut r = self.solver.fresh();
                for i in 0..arity {
                    let fx = if i == 0 {
                        self.solver.fresh()
                    } else {
                        Ty::pure()
                    };
                    r = self.solver.fresh().arrow(fx, r)
                }
                r
            }
        };
        let declared = f
            .requires
            .iter()
            .map(|(n, t)| (n.clone(), self.solver.named(t, &mut vars)))
            .collect::<Vec<_>>();
        self.names.insert(
            name.into(),
            Symbol {
                ty: ty.clone(),
                bounds: declared.clone(),
                evidence: vec![],
                rows: Default::default(),
                arity,
                module: f.head.module.clone(),
                public: f.head.public,
                origin,
            },
        );
        let mut c = Checker {
            definition: name,
            parameters: vars.clone(),
            groups,
            trace,
            macros,
            w: self,
            module: f.head.module.clone(),
            obligations: vec![],
            effects: vec![],
            numbers: vec![],
            instances: local::Instances::default(),
            quantified: Set::new(),
        };
        if let Body::Arms(arms) = &mut f.body {
            let mut residual = crate::effects::Application::default();
            c.arms(
                arms,
                &ty,
                &Scope::default(),
                at,
                f.sig.is_some(),
                Some(&mut residual),
            )?;
            c.w.names.get_mut(name).unwrap().rows = residual;
        }
        c.complete(name, f, vars)
    }
}
struct Finalize<'a> {
    warnings: Vec<Error>,
    world: &'a World,
    unique: Subst,
    known: Set<Ty>,
    quantified: Set<Ty>,
    witnesses: Subst,
}
impl Finalize<'_> {
    fn finish(&mut self, e: &mut Expr) -> Result<()> {
        let s = &self.world.solver;
        e.ty = s.resolve(&e.ty);
        if !self.unique.is_empty() {
            // Replacing a row tail may merge labels and close the row.
            // Canonicalize it before comparing the producer and its uses.
            e.ty = s.resolve(&e.ty.substitute(&self.unique));
        }
        if let Node::Try(x) = &e.node
            && !matches!(s.resolve(&x.ty).root(), "Option" | "Result")
        {
            return Err(Error::new("E305", e.at, "? requires Option or Result"));
        }
        if matches!(&e.node, Node::Array(xs) if xs.is_empty())
            && !e.ty.vars().is_subset(&self.known)
        {
            return Err(Error::new(
                "E303",
                e.at,
                "empty array requires a known element type",
            ));
        }
        if matches!(e.ty.root(), "Simd" | "Mask")
            && e.ty
                .parts()
                .1
                .last()
                .is_some_and(|n| matches!(n, Ty::Var(_)))
        {
            return Err(Error::new(
                "E301",
                e.at,
                "vector width must be known at compile time",
            ));
        }
        // Constraints have been discharged by the whole inference group.
        // Variables local to a monomorphic computation cannot acquire any
        // more information from callers. Keep generalized schemes untouched.
        let vars = e.ty.vars();
        if !vars.is_subset(&self.quantified) {
            if vars
                .iter()
                .any(|v| !self.quantified.contains(v) && !self.witnesses.contains_key(v))
            {
                self.world
                    .witnesses(&e.ty, &self.quantified, &mut self.witnesses, e.at)?;
            }
            e.ty = s.resolve(&e.ty.substitute(&self.witnesses));
        }
        // The legacy signatures have no failure channel. Warn on the
        // function value itself so passing it to fold cannot hide a NaN.
        if let Node::Var(name) = &e.node
            && matches!(name.as_str(), "Dict.insert" | "Set.insert")
            && let Ty::Fn(container, _, _) = &e.ty
            && let Some(key) = container.parts().1.first()
            && (matches!(key.root(), "f32" | "f64") || matches!(key, Ty::Var(_)))
        {
            let module = if name == "Dict.insert" { "Dict" } else { "Set" };
            self.warnings.push(Error::new(
                "W104",
                e.at,
                format!("{name} ignores NaN keys; use {module}.tryInsert to handle invalid keys"),
            ));
        }
        e.visit_mut(&mut |x| self.finish(x))?;
        if let Node::Let(_, Some(ann), _, _) = &mut e.node {
            *ann = s.resolve(
                &s.resolve(ann)
                    .substitute(&self.unique)
                    .substitute(&self.witnesses),
            );
        }
        Ok(())
    }
}
impl Checker<'_> {
    fn default_numbers(&mut self, start: usize) -> Result<()> {
        for (ty, s, at) in self.numbers.drain(start..) {
            let mut t = self.w.solver.resolve(&ty);
            let float = s.contains(['.', 'e', 'E']);
            if matches!(t, Ty::Var(_)) {
                let d = Ty::name(if float { "f32" } else { "i32" });
                self.w.solver.unify(&t, &d, at)?;
                t = d
            }
            let valid = crate::numeric::valid_literal(&s, &t);
            if !valid {
                return Err(Error::new(
                    "E202",
                    at,
                    format!("literal {s} cannot inhabit {t}"),
                ));
            }
        }
        Ok(())
    }
    fn literal(&mut self, s: &str, at: usize) -> Ty {
        if s.starts_with('"') {
            Ty::name("Text")
        } else if matches!(s, "true" | "false") {
            Ty::name("bool")
        } else {
            let t = self.w.solver.fresh();
            self.numbers.push((t.clone(), s.to_owned(), at));
            t
        }
    }
    // After resolution, optimizers and lowering must distinguish lexical
    // bindings from canonical globals, even inside a definition-site quote.
    fn local_key<'a>(&mut self, name: &'a str) -> std::borrow::Cow<'a, str> {
        if let Some(trace) = &mut self.trace {
            trace.lookup(name);
        }
        if !name.starts_with('#')
            && (self.w.functions.contains_key(name) || self.w.names.contains_key(name))
        {
            format!("#local:{name}").into()
        } else {
            name.into()
        }
    }
    fn lookup(
        &mut self,
        name: &mut String,
        scope: &Scope,
        at: usize,
        pending_rows: Option<&mut crate::effects::Application>,
    ) -> Result<Ty> {
        let local = self.local_key(name);
        if let Some(l) = scope.locals.get(local.as_ref()) {
            if let std::borrow::Cow::Owned(key) = local {
                *name = key
            }
            // A pure binding may generalize free variables in addition
            // to the explicit binders of its result. Freshen those first,
            // preserving correlations with the recorded obligations.
            let mut t = self.w.solver.resolve(&l.ty);
            if !l.parameters.is_empty() {
                // Only the original binders vary. An environment variable can
                // acquire new free variables after the scheme was created.
                let mut rename = Subst::new();
                for param in &l.parameters {
                    let fresh = self.w.solver.fresh();
                    self.instances.record(param, &fresh);
                    rename.insert(param.clone(), fresh);
                }
                self.obligations.extend(
                    l.bounds
                        .iter()
                        .map(|bound| bound.map(|ty| self.w.solver.resolve(ty).substitute(&rename))),
                );
                t = t.substitute(&rename);
                if !l.rows.is_empty() {
                    let fixed = self.fixed_variables(scope);
                    l.rows.instantiate(&self.w.solver, &rename).finish(
                        &mut self.w.solver,
                        &t,
                        &fixed,
                        pending_rows,
                    )?;
                }
                if let Some(uses) = &mut self.w.stage_uses {
                    let rename = std::sync::Arc::new(rename);
                    for param in rename.keys() {
                        uses.entry(param.clone()).or_default().push(rename.clone());
                    }
                }
            }
            if let Ty::Forall(_, body) = t {
                return Ok(self.w.solver.named(&body, &mut Subst::new()));
            }
            return Ok(t);
        }
        let key = self.w.lookup(&self.module, name);
        self.w.packages.require(&self.module, &key, at)?;
        if key == "Memory.withView" && !scope.ffi {
            return Err(Error::new(
                "E401",
                at,
                "Memory.withView requires an unsafe block",
            ));
        }
        if self.w.functions.contains_key(&key) {
            if let Some(ty) = self.declared_use(&key, at)? {
                *name = key;
                return Ok(ty);
            }
            crate::recurse(|| {
                self.w.infer_definition(
                    &key,
                    self.macros.as_deref_mut(),
                    self.trace.as_deref_mut(),
                    self.groups,
                )
            })?;
        }
        let pending = self.groups.recursive_use(&key);
        let s = self
            .w
            .names
            .get(&key)
            .ok_or_else(|| Error::new("E200", at, format!("unknown name {key}")))?;
        if matches!(s.origin, Origin::Method)
            && let Some(trace) = &mut self.trace
        {
            trace.observe(self.w, &key);
        }
        if let Origin::Constructor(owner) = &s.origin {
            self.w.data[owner].require_representation(&self.module, at)?;
        } else if !s.public && !s.module.is_empty() && s.module != self.module {
            return Err(Error::new("E401", at, format!("private name {key}")));
        }
        if !scope.ffi
            && (matches!(s.origin, Origin::Builtin) && crate::hardware::privileged(&key)
                || matches!(key.as_str(), "Memory.region" | "Memory.value")
                || self
                    .w
                    .functions
                    .get(&key)
                    .is_some_and(|f| f.head.has("host") || f.head.address_declaration()))
        {
            return Err(Error::new(
                "E401",
                at,
                format!("{key} requires an unsafe block"),
            ));
        }
        if matches!(s.origin, Origin::Foreign) && !scope.ffi {
            return Err(Error::new(
                "E401",
                at,
                "foreign function requires unsafe block",
            ));
        }
        *name = key;
        if pending {
            return Ok(s.ty.clone());
        }
        if !s.evidence.is_empty() || !s.rows.is_empty() {
            let fresh =
                s.ty.vars()
                    .into_iter()
                    .map(|v| (v, self.w.solver.fresh()))
                    .collect::<Subst>();
            self.obligations
                .extend(s.evidence.iter().map(|ob| ob.map(|t| t.substitute(&fresh))));
            let ty = s.ty.substitute(&fresh);
            if s.evidence.is_empty() {
                self.obligations.extend(
                    s.bounds
                        .iter()
                        .map(|(class, t)| Obligation::from((class.clone(), t.substitute(&fresh)))),
                );
            }
            if !s.rows.is_empty() {
                let mut rows = s.rows.instantiate(&self.w.solver, &fresh);
                rows.relocate(|_| at);
                let fixed = self.fixed_variables(scope);
                rows.finish(&mut self.w.solver, &ty, &fixed, pending_rows)?;
            }
            return Ok(ty);
        }
        let (t, b) = self.w.solver.instantiate(&s.ty, &s.bounds, &Set::new());
        if matches!(s.origin, Origin::Method)
            && let Some((slot, other)) = b.split_first()
        {
            self.obligations.push(slot.clone().into());
            self.obligations.extend(
                other
                    .iter()
                    .cloned()
                    .map(|bound| Obligation::method(slot, bound)),
            );
        } else {
            self.obligations.extend(b.into_iter().map(Obligation::from));
        }
        Ok(t)
    }
    fn arms(
        &mut self,
        arms: &mut [Arm],
        sig: &Ty,
        scope: &Scope,
        at: usize,
        declared: bool,
        mut pending: Option<&mut crate::effects::Application>,
    ) -> Result<()> {
        let arity = arms[0].args.len();
        let (params, output) = sig.split(arity);
        if params.len() != arity {
            return Err(Error::new("E101", at, "more patterns than arrow inputs"));
        }
        // A contextual lambda can have an explicitly quantified result
        // signature even while its own effect row is still inferred.
        let check_output = declared || output.quantified();
        let mut fx = Ty::pure();
        let mut t = sig;
        for i in 0..arity {
            if let Ty::Fn(_, e, r) = t {
                fx = (**e).clone();
                if i + 1 < arity && fx != Ty::pure() {
                    return Err(Error::new(
                        "E304",
                        at,
                        "partial application cannot run the body",
                    ));
                }
                t = r
            }
        }
        let outer = std::mem::take(&mut self.effects);
        let mut returns = crate::effects::Application::default();
        let mut join = crate::effects::Join::default();
        let fixed = if check_output {
            self.fixed_variables(scope)
        } else {
            Set::new()
        };
        for a in arms.iter_mut() {
            let mut env = scope.clone();
            env.output = Some(output.clone());
            env.guard = false;
            let mut seen = Set::new();
            for (pat, t) in a.args.iter_mut().zip(&params) {
                self.pattern(pat, t, &mut env, at, &mut seen)?
            }
            if let Some(guard) = &mut a.guard {
                env.guard = true;
                let before = self.effects.len();
                let g = self.expr(guard, &env)?;
                self.w.solver.unify(&Ty::name("bool"), &g, guard.at)?;
                for e in self.effects.drain(before..) {
                    self.w.solver.unify(&e, &Ty::pure(), guard.at)?
                }
                env.guard = false
            }
            let start = self.numbers.len();
            let actual = if check_output {
                self.expr_in(&mut a.body, &env, Some(&output), Some(&mut returns))?
            } else {
                let ty = self.pending_expr(&mut a.body, &env, None, pending.as_deref_mut())?;
                if matches!(ty, Ty::Forall(..)) {
                    self.open_result(&mut a.body, ty)
                } else {
                    ty
                }
            };
            if matches!(output, Ty::Forall(..)) {
                self.universal(&output, &actual, &env, start, a.body.at)?;
            } else if check_output {
                returns.accept(&mut self.w.solver, &output, &actual, a.body.at)?;
            } else {
                self.alternative(&mut join, actual, &env, a.body.at)?;
            }
        }
        if check_output {
            returns.solve(&mut self.w.solver, &Ty::unit(), &fixed)?;
        } else {
            let inferred = join.finish(&mut self.w.solver);
            self.w.solver.unify(&output, &inferred, at)?;
        }
        self.rows(&fx, at, declared)?;
        self.effects = outer;
        self.coverage(arms, &params, at)
    }
    fn rows(&mut self, expected: &Ty, at: usize, declared: bool) -> Result<()> {
        let mut row = crate::effects::Effects::default();
        for x in &self.effects {
            row.add(&self.w.solver.resolve(x))
        }
        row.infer(&mut self.w.solver, expected, at, declared)
    }
}
