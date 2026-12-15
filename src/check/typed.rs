//! A by-value macro runs after constraining its runtime arguments. Its code
//! sees only references to fresh locals. The checked input expressions remain
//! outside the generated body, in their original evaluation order.
use super::*;

impl Checker<'_> {
    pub(super) fn typed_macro(&mut self, e: &mut Expr, scope: &Scope) -> Result<Ty> {
        if let Some(trace) = &mut self.trace {
            trace.typed_macro = true;
        }
        let at = e.at;
        let Node::Macro(key, args) = &mut e.node else {
            unreachable!()
        };
        let key = key.trim_start_matches("::");
        let signature = self.macros.as_ref().expect("macro stage").signature(key);
        let signature = self.w.solver.named(signature, &mut Subst::new());
        let (inputs, result) = signature.split(args.len());
        let start = self.numbers.len();
        let mut rows = crate::effects::Application::default();
        for (arg, expected) in args.iter_mut().zip(&inputs) {
            let ty = self.expr_in(arg, scope, Some(expected), Some(&mut rows))?;
            rows.accept(&mut self.w.solver, expected, &ty, arg.at)?;
        }
        let fixed = self.fixed_variables(scope);
        rows.solve(&mut self.w.solver, &result, &fixed)?;
        self.default_numbers(start)?;
        let mut inner = scope.clone();
        inner.macro_depth += 1;
        let macros = self.macros.as_deref_mut().unwrap();
        let mut bindings = Vec::new();
        for (arg, t) in args.iter_mut().zip(inputs) {
            let ty = self.w.solver.resolve(&t);
            if !ty.vars().is_empty() {
                return Err(Error::new(
                    "E502",
                    arg.at,
                    format!("@{key} requires an input type independent of its expansion"),
                ));
            }
            let name = macros.fresh();
            let mut local = Expr::var(arg.at, &name);
            local.ty = ty.clone();
            inner.locals.insert(name.clone(), Local::mono(ty));
            bindings.push((name, std::mem::replace(arg, local)));
        }
        let result = self.w.solver.resolve(&result);
        if !result.vars().is_empty() {
            return Err(Error::new(
                "E502",
                at,
                format!("undetermined result type of @{key}"),
            ));
        }
        macros.typed(self.w, e, &self.module, scope.ffi, scope.macro_depth)?;
        macros.observe_typed(self.definition, &self.module, e)?;
        let actual = self.expr(e, &inner)?;
        self.w
            .solver
            .accept(&result, &actual, at)
            .map_err(|err| err.traced(&e.expansion))?;
        for (name, input) in bindings.into_iter().rev() {
            let body = std::mem::replace(e, Expr::new(at, Node::Tuple(vec![])));
            *e = input.bind(Pat::Bind(name), body);
            e.ty = result.clone();
        }
        Ok(result)
    }
}
