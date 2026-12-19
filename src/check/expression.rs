use super::*;
use crate::effects::Application;

struct BindingStart {
    effects: usize,
    numbers: usize,
    obligations: usize,
}

// Grouping is a property of a call, not of arbitrary tuple unification.
fn argument_hint(f: &Expr, width: usize, tuple: bool) -> String {
    let name = match &f.node {
        Node::Var(n) if !n.contains('#') => n.as_str(),
        _ => "f",
    };
    let fields = match width {
        2 => "x, y".to_owned(),
        3 => "x, y, z".to_owned(),
        _ => (1..=width)
            .map(|i| format!("x{i}"))
            .collect::<Vec<_>>()
            .join(", "),
    };
    if tuple {
        format!("use {name}(({fields})) for one tuple")
    } else {
        format!("use {name}({fields}) for separate arguments")
    }
}

impl Checker<'_> {
    pub(super) fn expr(&mut self, e: &mut Expr, scope: &Scope) -> Result<Ty> {
        self.expr_in(e, scope, None, None)
    }

    pub(super) fn expr_in(
        &mut self,
        e: &mut Expr,
        scope: &Scope,
        hint: Option<&Ty>,
        pending: Option<&mut Application>,
    ) -> Result<Ty> {
        // Delay a function argument's constraints until its caller has
        // accounted for the bounds on the callback's inputs and result.
        let nested = pending.filter(|_| matches!(hint, Some(Ty::Fn(..))));
        let ty = self.pending_expr(e, scope, hint, nested)?;
        if matches!(ty, Ty::Forall(..)) && !hint.is_some_and(|h| h.alpha_equivalent(&ty)) {
            return Ok(self.open_result(e, ty));
        }
        Ok(ty)
    }

    pub(super) fn pending_expr(
        &mut self,
        e: &mut Expr,
        scope: &Scope,
        hint: Option<&Ty>,
        pending: Option<&mut Application>,
    ) -> Result<Ty> {
        crate::recurse(|| {
            let start = self.binding_start();
            let ty = self.infer_expr(e, scope, hint, pending)?;
            if let Some(expected @ Ty::Tuple(_)) = hint
                && expected.quantified()
                && Self::needs_pack(expected, &ty)
            {
                return self.pack_tuple(e, expected, scope, start);
            }
            Ok(ty)
        })
        .map_err(|err| err.traced(&e.expansion))
    }
    pub(super) fn alternative(
        &mut self,
        join: &mut crate::effects::Join,
        value: Ty,
        scope: &Scope,
        at: usize,
    ) -> Result<()> {
        let fixed = if matches!(self.w.solver.resolve(&value), Ty::Fn(..)) {
            self.fixed_variables(scope)
        } else {
            Set::new()
        };
        join.push(&mut self.w.solver, value, &fixed, at)
    }
    fn infer_expr(
        &mut self,
        e: &mut Expr,
        scope: &Scope,
        hint: Option<&Ty>,
        pending: Option<&mut Application>,
    ) -> Result<Ty> {
        if matches!(&e.node,Node::Macro(n,_) if n.starts_with("::")) {
            return self.typed_macro(e, scope);
        }
        let at = e.at;
        let ty = match &mut e.node {
            Node::Var(n) => {
                let start = self.obligations.len();
                let ty = self.lookup(n, scope, at, pending)?;
                if e.expansion.is_some() {
                    for obligation in &mut self.obligations[start..] {
                        obligation.source = Some((at, e.expansion.clone()));
                    }
                }
                ty
            }
            Node::Lit(x) => self.literal(x, at),
            Node::Vector(_) => unreachable!("vector constants are materialized after checking"),
            Node::Tuple(xs) => self.tuple(xs, scope, hint)?,
            Node::Array(xs) => {
                let mut join = crate::effects::Join::default();
                for x in xs {
                    let actual = self.expr(x, scope)?;
                    self.alternative(&mut join, actual, scope, x.at)?
                }
                Ty::name("Array").app(join.finish(&mut self.w.solver))
            }
            Node::Call(f, args) => self.call(f, args, scope, pending)?,
            Node::Lambda(arms) => self.lambda(arms, scope, hint, at, pending)?,
            Node::Op(op, x, y) => {
                let left = self.expr(x, scope)?;
                let right = self.expr(y, scope)?;
                self.operator(op, left, right, scope, at)?
            }
            Node::Let(p, ann, v, body) => {
                let inner = self.binding(p, ann, v, scope, &e.expansion, at)?;
                self.pending_expr(body, &inner, hint, pending)?
            }
            Node::Unsafe(x) => {
                let mut env = scope.clone();
                env.ffi = true;
                self.pending_expr(x, &env, hint, pending)?
            }
            Node::Try(x) => self.propagate(x, scope, at)?,
            Node::Update(..) => return self.update(e, scope),
            Node::Macro(name, args) if name == "pack" => {
                self.pack(args, scope, &e.expansion, at)?
            }
            Node::Macro(name, args) => self.intrinsic(name, args, scope, at)?,
            Node::Splice(_) | Node::Quote(_) | Node::Tokens(_) => {
                return Err(Error::new("E502", at, "syntax object outside macro"));
            }
        };
        e.ty = ty.clone();
        Ok(ty)
    }
    // Evaluate the receiver once. The remaining arguments of the immediate
    // match stay in source order, including effects and early returns.
    fn update(&mut self, e: &mut Expr, scope: &Scope) -> Result<Ty> {
        let at = e.at;
        let Node::Update(mut base, edits) = std::mem::replace(&mut e.node, Node::Tuple(vec![]))
        else {
            unreachable!()
        };
        let raw = self.expr(&mut base, scope)?;
        let ty = self.w.solver.resolve(&raw);
        let invalid = || Error::new("E101", at, "update requires a single constructor");
        let data = self.w.data.get(ty.root()).ok_or_else(invalid)?;
        data.require_representation(&self.module, at)?;
        let [(tag, fields)] = data.variants.as_slice() else {
            return Err(invalid());
        };
        let ctor = format!("::{}{tag}", data.head.module);
        let source = format!("#record{at}");
        let mut inputs = vec![Expr::var(at, &source)];
        let mut names: Vec<_> = (0..fields.len()).map(|i| format!("#old{i}")).collect();
        let mut preserved: Vec<_> = names.iter().cloned().map(Pat::Bind).collect();
        let mut replacements = Vec::new();
        for (label, pos, value) in edits {
            let i = data.field_names[0]
                .iter()
                .position(|name| name.as_ref() == Some(&label))
                .ok_or_else(|| Error::new("E101", pos, format!("unknown field {label}")))?;
            names[i] = format!("#new{i}");
            preserved[i] = Pat::Bind("_".into());
            replacements.push(Pat::Bind(names[i].clone()));
            inputs.push(value);
        }
        let mut patterns = vec![Pat::Tag(ctor.clone(), preserved)];
        patterns.extend(replacements);
        let args = names.into_iter().map(|name| Expr::var(at, name)).collect();
        let mut body = Expr::lambda(at, patterns, Expr::var(at, ctor).call(args)).call(inputs);
        let mut inner = scope.clone();
        inner.locals.insert(source.clone(), Local::mono(ty.clone()));
        let result = self.expr(&mut body, &inner)?;
        self.w.solver.unify(&ty, &result, at)?;
        e.node = Node::Let(Pat::Bind(source), None, base, Box::new(body));
        e.ty = ty.clone();
        Ok(ty)
    }

    fn binding_start(&self) -> BindingStart {
        BindingStart {
            effects: self.effects.len(),
            numbers: self.numbers.len(),
            obligations: self.obligations.len(),
        }
    }

    fn needs_pack(expected: &Ty, actual: &Ty) -> bool {
        match (expected, actual) {
            (Ty::Tuple(xs), Ty::Tuple(ys)) if xs.len() == ys.len() => {
                xs.iter().zip(ys).any(|(x, y)| Self::needs_pack(x, y))
            }
            (Ty::Forall(..), _) => !expected.alpha_equivalent(actual),
            _ => false,
        }
    }

    // An already inferred product does not yet have the adapter tables
    // required by a quantified field. Destructure once, then use the same
    // generalization and escape checks as a source-level tuple literal.
    fn pack_tuple(
        &mut self,
        e: &mut Expr,
        expected: &Ty,
        scope: &Scope,
        start: BindingStart,
    ) -> Result<Ty> {
        let Ty::Tuple(fields) = expected else {
            unreachable!()
        };
        let at = e.at;
        let (patterns, mut items): (Vec<_>, Vec<_>) = (0..fields.len())
            .map(|i| {
                let name = format!("#product.{}.{i}", scope.locals.len());
                (Pat::Bind(name.clone()), Expr::var(at, name))
            })
            .unzip();
        let mut pattern = Pat::Tuple(patterns);
        let inner = self.introduce(&mut pattern, &e.ty, scope, at, start)?;
        let ty = self.tuple(&mut items, &inner, Some(expected))?;
        let mut body = Expr::new(at, Node::Tuple(items));
        body.ty = ty.clone();
        body.expansion = e.expansion.clone();
        let input = std::mem::replace(e, Expr::new(at, Node::Tuple(vec![])));
        e.expansion = input.expansion.clone();
        e.ty = ty.clone();
        e.node = Node::Let(pattern, None, Box::new(input), Box::new(body));
        Ok(ty)
    }

    fn tuple(&mut self, xs: &mut [Expr], scope: &Scope, hint: Option<&Ty>) -> Result<Ty> {
        let hints = match hint {
            Some(Ty::Tuple(fields)) if fields.len() == xs.len() => fields.as_slice(),
            _ => &[],
        };
        let mut fields = Vec::with_capacity(xs.len());
        for (k, x) in xs.iter_mut().enumerate() {
            let start = self.numbers.len();
            let hint = hints.get(k);
            let ty = self.expr_in(x, scope, hint, None)?;
            if let Some(scheme @ Ty::Forall(..)) = hint {
                self.universal(scheme, &ty, scope, start, x.at)?;
                fields.push(scheme.clone());
            } else {
                fields.push(ty);
            }
        }
        Ok(Ty::Tuple(fields))
    }

    pub(super) fn universal(
        &mut self,
        scheme: &Ty,
        actual: &Ty,
        scope: &Scope,
        start: usize,
        at: usize,
    ) -> Result<()> {
        self.default_numbers(start)?;
        let fixed = self.fixed_variables(scope);
        self.w.solver.check_argument(scheme, actual, fixed, at)?;
        self.record_scheme(scheme, actual);
        Ok(())
    }

    fn record_scheme(&mut self, scheme: &Ty, actual: &Ty) {
        let vars = self.w.solver.resolve(actual).vars();
        // A declared binder supplies the missing context of an empty
        // literal, but free variables of its enclosing type do not.
        let free = self.w.solver.resolve(scheme).vars();
        self.instances
            .explicit
            .extend(vars.difference(&free).cloned());
        self.quantified.extend(vars);
    }

    fn lambda(
        &mut self,
        arms: &mut [Arm],
        scope: &Scope,
        hint: Option<&Ty>,
        at: usize,
        pending: Option<&mut Application>,
    ) -> Result<Ty> {
        let arity = arms[0].args.len();
        // Only explicit universal binders can introduce a higher-rank
        // parameter. Infer monotypes and the body's effects as usual.
        let instantiated;
        let hint = if let Some(Ty::Forall(_, body)) = hint {
            instantiated = self.w.solver.named(body, &mut Subst::new());
            Some(&instantiated)
        } else {
            hint
        };
        let (params, result) = hint
            .filter(|ty| ty.quantified())
            .map(|ty| ty.split(arity))
            .unzip();
        let mut ty = result
            .filter(Ty::quantified)
            .unwrap_or_else(|| self.w.solver.fresh());
        for index in (0..arity).rev() {
            let fx = if index + 1 == arity {
                self.w.solver.fresh()
            } else {
                Ty::pure()
            };
            let input = params
                .as_ref()
                .and_then(|args| args.get(index))
                .filter(|arg| arg.quantified())
                .cloned()
                .unwrap_or_else(|| self.w.solver.fresh());
            ty = input.arrow(fx, ty);
        }
        self.arms(arms, &ty, scope, at, false, pending)?;
        Ok(ty)
    }

    pub(super) fn open_result(&mut self, e: &mut Expr, scheme: Ty) -> Ty {
        let Ty::Forall(_, body) = &scheme else {
            unreachable!()
        };
        let ty = self.w.solver.named(body, &mut Subst::new());
        let mut result = Expr::var(e.at, "#result");
        result.ty = ty.clone();
        let input = std::mem::replace(e, Expr::new(e.at, Node::Tuple(vec![])));
        e.expansion = input.expansion.clone();
        e.node = Node::Let(
            Pat::Bind("#result".into()),
            None,
            Box::new(input),
            Box::new(result),
        );
        e.ty = ty.clone();
        ty
    }

    fn call(
        &mut self,
        f: &mut Expr,
        args: &mut Vec<Expr>,
        scope: &Scope,
        pending: Option<&mut Application>,
    ) -> Result<Ty> {
        let mut rows = Application::default();
        let mut before_inference = None;
        let mut t = self.pending_expr(f, scope, None, Some(&mut rows))?;
        if matches!(t, Ty::Forall(..)) {
            t = self.open_result(f, t);
        }
        let mut i = 0;
        while i < args.len() {
            if matches!(t, Ty::Forall(..)) {
                // The next argument applies to the returned value. Keep
                // the producer and all prefix arguments before that use.
                let prefix = args.drain(..i).collect();
                let callee = std::mem::replace(f, Expr::new(f.at, Node::Tuple(vec![])));
                *f = callee.call(prefix);
                f.ty = t.clone();
                t = self.open_result(f, t);
                i = 0;
            }
            let count = args.len();
            let x = &mut args[i];
            let start = self.numbers.len();
            let hint = match &t {
                Ty::Fn(input, _, _) => Some(input.as_ref()),
                _ => None,
            };
            let actual = self.expr_in(x, scope, hint, Some(&mut rows))?;
            let (input, eff, out) = match self.w.solver.resolve(&t) {
                Ty::Fn(i, e, o) => (*i, *e, *o),
                Ty::Var(_) => {
                    let s = &mut self.w.solver;
                    let (eff, out) = (s.fresh(), s.fresh());
                    s.unify(&t, &actual.clone().arrow(eff.clone(), out.clone()), x.at)?;
                    (actual.clone(), eff, out)
                }
                t => {
                    return Err(Error::new(
                        "E201",
                        x.at,
                        format!("cannot apply another argument to {t}"),
                    ));
                }
            };
            if matches!(input, Ty::Forall(..)) {
                // Outer literals may still acquire a type from a later argument.
                self.default_numbers(start)?;
                let mut fixed = self.fixed_variables(scope);
                fixed.extend(self.w.solver.resolve(&out).vars());
                fixed.extend(self.w.solver.resolve(&eff).vars());
                rows.accept_scheme(&mut self.w.solver, &input, &actual, fixed, x.at)?;
                self.record_scheme(&input, &actual);
            } else {
                // An unknown callback may acquire the callee's row
                // variables in contravariant positions. They are still
                // inference variables, not captured rows of the caller.
                if matches!(input, Ty::Fn(..)) && matches!(actual, Ty::Var(_)) {
                    before_inference.get_or_insert_with(|| self.fixed_variables(scope));
                }
                // Numeric literals are normally defaulted after the whole group.
                // A literal can never be a tuple. Report the grouping while the
                // callee and argument positions are still available.
                if i == 0
                    && let Ty::Tuple(fields) = &input
                    && fields.len() >= 2
                    && matches!(x.node, Node::Lit(_))
                {
                    let hint = argument_hint(f, fields.len(), true);
                    if count > 1 && !matches!(out, Ty::Fn(..) | Ty::Var(_) | Ty::Forall(..)) {
                        return Err(Error::new(
                            "E201",
                            args[1].at,
                            format!("cannot apply another argument to {out} ({hint})"),
                        ));
                    }
                    return Err(Error::new(
                        "E202",
                        x.at,
                        format!("expected {input}, found a literal ({hint})"),
                    ));
                }
                rows.accept(&mut self.w.solver, &input, &actual, x.at)
                    .map_err(|mut err| {
                        if i == 0 && err.code == "E202" {
                            let hint = match (&input, &actual) {
                                (Ty::Tuple(_), Ty::Tuple(_)) => None,
                                (Ty::Tuple(fields), _) if fields.len() >= 2 => {
                                    Some(argument_hint(f, fields.len(), true))
                                }
                                (_, Ty::Tuple(fields))
                                    if fields.len() >= 2
                                        && count == 1
                                        && t.split(fields.len()).0.len() == fields.len() =>
                                {
                                    Some(argument_hint(f, fields.len(), false))
                                }
                                _ => None,
                            };
                            if let Some(hint) = hint {
                                err.message.push_str(&format!(" ({hint})"));
                            }
                        }
                        err
                    })?;
            }
            self.effects.push(eff);
            t = out;
            i += 1;
        }
        if !rows.is_empty() {
            let fixed = self.fixed_variables(scope);
            let fixed = rows.preserve_inputs(&self.w.solver, &fixed, before_inference.as_ref());
            rows.finish(&mut self.w.solver, &t, fixed, pending)?;
        }
        Ok(t)
    }

    fn operator(&mut self, op: &str, left: Ty, right: Ty, scope: &Scope, at: usize) -> Result<Ty> {
        Ok(if op == "orelse" {
            let s = &mut self.w.solver;
            let elem = s.fresh();
            s.unify(&Ty::name("Option").app(elem.clone()), &left, at)?;
            let mut join = crate::effects::Join::default();
            join.push(s, elem, &Set::new(), at)?;
            self.alternative(&mut join, right, scope, at)?;
            join.finish(&mut self.w.solver)
        } else {
            self.w.solver.unify(&left, &right, at)?;
            match op {
                "&&" | "||" => {
                    self.w.solver.unify(&Ty::name("bool"), &left, at)?;
                    left
                }
                "==" | "!=" | "<" | ">" | "<=" | ">=" => {
                    let t = self.w.solver.resolve(&left);
                    if t.root() == "Simd" {
                        Ty::name("Mask").app(t.parts().1[1].clone())
                    } else {
                        let class = if matches!(op, "==" | "!=") {
                            comparison::EQUALITY
                        } else {
                            comparison::ORDER
                        };
                        self.obligations.extend(
                            self.w
                                .comparison(class, &t, at)?
                                .into_iter()
                                .map(Obligation::from),
                        );
                        Ty::name("bool")
                    }
                }
                _ => {
                    self.obligations.push(("Num".into(), left.clone()).into());
                    left
                }
            }
        })
    }

    fn binding(
        &mut self,
        p: &mut Pat,
        ann: &mut Option<Ty>,
        v: &mut Expr,
        scope: &Scope,
        origin: &OriginTrace,
        at: usize,
    ) -> Result<Scope> {
        let start = self.binding_start();
        if let Some(t2) = ann {
            let module = origin.as_ref().map_or(&self.module, |x| &x.module);
            *t2 = self.w.resolve_type(t2, module, false, at)?;
            // Resolve outer type parameters in their declaring scope.
            // Other free names share one inference variable per annotation.
            // Explicit binders shadow both sets, including in field types.
            *t2 = self.w.solver.named(t2, &mut self.parameters.clone());
            if self.parameters.is_empty() || t2.vars().is_empty() {
                self.w.kind(t2, &crate::kind::Kind::Type, &[], at)?;
            } else {
                let symbol = &self.w.names[self.definition];
                let combined = Ty::Tuple(vec![symbol.ty.clone(), t2.clone()]);
                self.w
                    .kind(&combined, &crate::kind::Kind::Type, &symbol.bounds, at)?;
            }
            if let Some(trace) = &mut self.trace {
                trace.dynamic_types(t2);
            }
        }
        let mut pending = Application::default();
        let mut t = if matches!(p, Pat::Bind(_)) {
            self.pending_expr(
                v,
                scope,
                ann.as_ref(),
                matches!(ann, None | Some(Ty::Fn(..))).then_some(&mut pending),
            )?
        } else {
            self.expr_in(v, scope, ann.as_ref(), Some(&mut pending))?
        };
        if let Some(t2) = ann {
            if matches!(t2, Ty::Forall(..)) {
                // Check a local universal signature at its definition, even
                // when all uses happen to request the same concrete type.
                self.universal(t2, &t, scope, start.numbers, at)?;
            } else if !pending.is_empty() {
                pending.accept(&mut self.w.solver, t2, &t, at)?;
                let fixed = self.fixed_variables(scope);
                std::mem::take(&mut pending).solve(&mut self.w.solver, &Ty::unit(), &fixed)?;
            } else {
                self.w.solver.accept(t2, &t, at)?;
            }
            t = t2.clone();
        }
        let mut inner = self.introduce(p, &t, scope, at, start)?;
        if !pending.is_empty() {
            if let Pat::Bind(name) = p
                && let Some(local) = inner.locals.get_mut(name)
                && !local.parameters.is_empty()
            {
                local.rows = pending;
            } else {
                let fixed = self.fixed_variables(scope);
                pending.solve(&mut self.w.solver, &t, &fixed)?;
            }
        }
        Ok(inner)
    }

    fn introduce(
        &mut self,
        p: &mut Pat,
        t: &Ty,
        scope: &Scope,
        at: usize,
        start: BindingStart,
    ) -> Result<Scope> {
        let mut inner = scope.clone();
        self.pattern(p, t, &mut inner, at, &mut Set::new())?;
        if !p.irrefutable() {
            return Err(Error::new(
                "E102",
                at,
                "a local binding must be irrefutable",
            ));
        }
        if self.effects[start.effects..]
            .iter()
            .all(|x| self.w.solver.resolve(x) == Ty::pure())
        {
            self.generalize(p, scope, &mut inner, start.numbers, start.obligations);
        }
        Ok(inner)
    }

    fn propagate(&mut self, x: &mut Expr, scope: &Scope, at: usize) -> Result<Ty> {
        if scope.guard {
            return Err(Error::new("E305", at, "cannot return from a guard"));
        }
        let t = self.expr(x, scope)?;
        // Both sides share a unary constructor (including Result's
        // error type). The callback body can determine it later.
        let solver = &mut self.w.solver;
        let container = solver.fresh();
        let value = solver.fresh();
        let other = solver.fresh();
        solver
            .unify(&container.clone().app(value.clone()), &t, at)
            .map_err(|_| Error::new("E305", at, "? requires Option or Result"))?;
        solver.unify(scope.output.as_ref().unwrap(), &container.app(other), at)?;
        Ok(value)
    }

    fn pack(
        &mut self,
        args: &mut [Expr],
        scope: &Scope,
        origin: &OriginTrace,
        at: usize,
    ) -> Result<Ty> {
        let [class, value] = args else {
            return Err(Error::new("E301", at, "use @pack(Protocol, value)"));
        };
        let Node::Var(n) = &mut class.node else {
            return Err(Error::new("E301", at, "expected protocol name"));
        };
        let module = origin.as_ref().map_or(&self.module, |x| &x.module);
        *n = self.w.protocol_name(n, module, false, at)?;
        self.w
            .protocol_name(&format!("::{n}"), &self.module, false, at)?;
        self.w.dynamic(n, at)?;
        if let Some(trace) = &mut self.trace {
            trace.protocol(n);
        }
        let ty = self.expr(value, scope)?;
        let slot = (n.clone(), ty);
        let proto = &self.w.protocols[n];
        self.obligations.push(slot.clone().into());
        for method in proto.methods.values().filter(|m| !m.requires.is_empty()) {
            let specialized = method.for_receiver(&proto.param, &slot.1);
            self.obligations.extend(
                specialized
                    .requires
                    .into_iter()
                    .map(|bound| Obligation::method(&slot, bound)),
            );
        }
        Ok(Ty::name("dyn").app(Ty::name(&*n)))
    }

    fn intrinsic(&mut self, name: &str, args: &mut [Expr], scope: &Scope, at: usize) -> Result<Ty> {
        if args.len() != 1 {
            return Err(Error::new("E502", at, "expected one typed argument"));
        }
        let before = self.effects.len();
        let t = self.expr(&mut args[0], scope)?;
        Ok(if name == "eval" {
            if let Some(name) = crate::ir::free_names(&args[0])
                .iter()
                .find(|name| scope.locals.contains_key(*name))
            {
                return Err(Error::new(
                    "E504",
                    at,
                    format!("constant expression captures runtime binding {name}"),
                ));
            }
            for e in self.effects.drain(before..) {
                self.w.solver.unify(&e, &Ty::pure(), at)?
            }
            t
        } else {
            Ty::name("Text")
        })
    }
}
impl Pat {
    pub(crate) fn irrefutable(&self) -> bool {
        match self {
            Pat::Bind(_) => true,
            Pat::Tuple(xs) => xs.iter().all(Pat::irrefutable),
            _ => false,
        }
    }
}
