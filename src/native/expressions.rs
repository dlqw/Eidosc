use super::*;

fn binary(op: &str, input: &Ty, lhs: &str, rhs: &str) -> String {
    if op == "orelse" {
        return format!("(match {lhs}{{Some(value)=>value,None=>{rhs}}})");
    }
    let vector = input.root() == "Simd";
    let elem = if vector { input.parts().1[0] } else { input };
    let method = match op {
        "+" => Some("wrapping_add"),
        "-" => Some("wrapping_sub"),
        "*" => Some("wrapping_mul"),
        "/" => Some("checked_div"),
        "%" => Some("checked_rem"),
        _ => None,
    }
    .filter(|_| !matches!(elem.root(), "f32" | "f64"));
    let apply = |a: &str, b: &str| match method {
        Some(name @ ("checked_div" | "checked_rem")) => {
            format!("({a}).{name}({b}).expect(\"invalid integer division\")")
        }
        Some(name) => format!("({a}).{name}({b})"),
        None => format!("({a} {op} {b})"),
    };
    if vector {
        format!("({lhs}).zip({rhs},|a,b|{})", apply("a", "b"))
    } else {
        apply(lhs, rhs)
    }
}
impl Env {
    pub(super) fn before(&self, remaining: &[Expr]) -> Self {
        let mut env = self.clone();
        for e in remaining {
            remove_uses(e, &mut env.last)
        }
        env
    }
}
fn remove_uses(e: &Expr, live: &mut Set<String>) {
    if let Node::Var(n) = &e.node {
        live.remove(n);
    }
    for x in e.children() {
        remove_uses(x, live)
    }
}
impl Native<'_> {
    pub(super) fn args(&mut self, xs: &[Expr], env: &Env) -> Result<Vec<String>> {
        xs.iter()
            .enumerate()
            .map(|(i, x)| self.expr(x, &mut env.before(&xs[i + 1..])))
            .collect()
    }
    fn binder(&mut self, p: &Pat, ty: &Ty, env: &mut Env) -> String {
        match p {
            Pat::Tuple(ps) => {
                let Ty::Tuple(fields) = ty else {
                    unreachable!()
                };
                let parts = ps
                    .iter()
                    .zip(fields)
                    .map(|(p, field)| {
                        let binding = self.binder(p, field, env);
                        if matches!(field, Ty::Forall(..)) {
                            format!("PolyField({binding},_)")
                        } else {
                            binding
                        }
                    })
                    .collect();
                self.tuple_value(parts)
            }
            Pat::Bind(n) if n != "_" => {
                let id = self.fresh();
                env.polymorphic.remove(n);
                env.schemes.remove(n);
                if matches!(ty, Ty::Forall(..)) || !ty.vars().is_empty() {
                    env.schemes.insert(n.clone(), ty.clone());
                }
                env.values.insert(n.clone(), id.clone());
                env.last.insert(n.clone());
                id
            }
            _ => "_".into(),
        }
    }
    pub(super) fn binding(
        &mut self,
        p: &Pat,
        v: &Expr,
        body: &Expr,
        env: &mut Env,
    ) -> Result<String> {
        if let Pat::Bind(n) = p
            && matches!(v.ty, Ty::Fn(..))
            && !v.ty.vars().is_empty()
            && matches!(v.node, Node::Var(_) | Node::Lambda(_))
        {
            env.polymorphic.insert(n.clone(), v.clone());
            return Ok(String::new());
        }
        // Let-polymorphic partial applications share their already evaluated
        // captures. Only the call adapter varies between use sites.
        if let Pat::Bind(n) = p
            && matches!(v.ty, Ty::Fn(..))
            && !v.ty.vars().is_empty()
            && let Node::Call(f, inputs) = &v.node
            && let Node::Var(base) = &f.node
            && self
                .w
                .names
                .get(base)
                .is_some_and(|s| s.arity > inputs.len())
        {
            let mut pre = String::new();
            let mut held = Vec::new();
            for (input, code) in inputs
                .iter()
                .zip(self.args(inputs, &env.before(std::slice::from_ref(body)))?)
            {
                let id = self.fresh();
                let key = format!("#hold_{id}");
                write!(pre, "let {id}={code};").unwrap();
                env.values.insert(key.clone(), id);
                held.push(Expr {
                    node: Node::Var(key),
                    at: input.at,
                    expansion: input.expansion.clone(),
                    ty: input.ty.clone(),
                });
            }
            let mut partial = v.clone();
            partial.node = Node::Call(f.clone(), held);
            env.polymorphic.insert(n.clone(), partial);
            return Ok(pre);
        }
        let val = self.expr(v, &mut env.before(std::slice::from_ref(body)))?;
        let pat = self.binder(p, &v.ty, env);
        Ok(format!("let {pat}={val};"))
    }
    pub(super) fn expr(&mut self, e: &Expr, env: &mut Env) -> Result<String> {
        crate::recurse(|| self.expression(e, env))
    }
    fn expression(&mut self, e: &Expr, env: &mut Env) -> Result<String> {
        let ty = &e.ty;
        if let Some(entries) = self.layouts.get(ty).cloned()
            && matches!(&e.node, Node::Lambda(_) | Node::Var(_))
            && !matches!(&e.node,Node::Var(n) if env.values.contains_key(n) && !env.polymorphic.contains_key(n))
        {
            return self.function_table(e, &entries, env);
        }
        let code = match &e.node {
            Node::Lit(s) if s.starts_with('"') => format!("String::from({s})"),
            Node::Lit(s) if matches!(s.as_str(), "true" | "false") => s.clone(),
            Node::Lit(s) if matches!(s.as_str(), "NaN" | "inf" | "-inf") => {
                let variant = match s.as_str() {
                    "NaN" => "NAN",
                    "inf" => "INFINITY",
                    _ => "NEG_INFINITY",
                };
                format!("{}::{variant}", self.rust_ty(ty))
            }
            Node::Lit(s) => {
                fixed_literal(ty, s).unwrap_or_else(|| format!("({s}{})", self.rust_ty(ty)))
            }
            Node::Var(n) => {
                if let Some(mut origin) = env.polymorphic.get(n).cloned() {
                    let mut s = self.w.solver.clone();
                    s.accept(ty, &origin.ty, e.at)?;
                    specialize(&mut origin, &s)?;
                    let mut nested = env.clone();
                    nested.polymorphic.remove(n);
                    nested.last.clear();
                    return self.expr(&origin, &mut nested);
                }
                if let Some(source) = env.schemes.get(n)
                    && source != ty
                {
                    if matches!(source, Ty::Forall(..)) {
                        return self.project_parameter(source, ty, &env.values[n], e.at);
                    }
                    let convert = self.conversion(source, ty, e.at)?;
                    return Ok(format!("{convert}(&{})", env.values[n]));
                }
                if let Some(x) = env.read(n) {
                    x
                } else {
                    self.known(n, ty, &[], env, e.at)?
                }
            }
            Node::Tuple(xs) => {
                let Ty::Tuple(fields) = ty else {
                    return Err(Error::new("E600", e.at, "expected a tuple"));
                };
                self.tuple_items(fields, xs, env)?
            }
            Node::Array(xs) => format!("Arc::new(vec![{}])", join(self.args(xs, env)?)),
            Node::Vector(xs) => format!("Simd([{}])", join(self.args(xs, env)?)),
            Node::Op(op, x, y) => {
                let lhs = self.expr(x, &mut env.before(std::slice::from_ref(y)))?;
                let rhs = self.expr(y, env)?;
                binary(op, &x.ty, &lhs, &rhs)
            }
            Node::Let(p, _, v, b) => {
                let mut inner = env.clone();
                let pre = self.binding(p, v, b, &mut inner)?;
                let end = self.expr(b, &mut inner)?;
                format!("{{{pre}{end}}}")
            }
            Node::Try(x) => format!("({})?", self.expr(x, env)?),
            Node::Unsafe(x) => format!("unsafe{{{}}}", self.expr(x, env)?),
            Node::Macro(n, args) if n == "pack" => self.pack(&args[1], ty, env)?,
            Node::Macro(_, args) => {
                let value = self.expr(&args[0], env)?;
                let result = format!("String::from({:?})", args[0].ty.to_string());
                format!("{{let _={value};{result}}}")
            }
            Node::Call(f, args) => {
                if let Node::Var(n) = &f.node
                    && !env.values.contains_key(n)
                    && !env.polymorphic.contains_key(n)
                {
                    return self.known(n, &f.ty, args, env, e.at);
                }
                let first = self.expr(f, &mut env.before(args))?;
                self.call_args(&f.ty, args, env)?
                    .into_iter()
                    .fold(first, |s, a| format!("({s}).call({a})"))
            }
            Node::Lambda(arms) => {
                let (types, result) = ty.split(arms[0].args.len());
                let names = types.iter().map(|_| self.fresh()).collect::<Vec<_>>();
                let mut nested = env.clone();
                nested.last.clear();
                let mut captures = vec![];
                let mut unused = env.values.keys().cloned().collect::<Set<_>>();
                remove_uses(e, &mut unused);
                for (n, value) in &env.values {
                    if !unused.contains(n) {
                        let id = self.fresh();
                        captures.push((id.clone(), format!("({value}).clone()")));
                        nested.values.insert(n.clone(), id);
                    }
                }
                // The final Fn may be invoked repeatedly. Give each call
                // its own owners for the earlier arguments, even when the
                // selected pattern consumes or discards them.
                let mut body = String::new();
                for name in names.iter().take(names.len().saturating_sub(1)) {
                    write!(body, "let {name}={name}.clone();").unwrap();
                }
                body.push_str(&self.branches(arms, &types, &names, &nested, None, &result)?);
                self.curry(&types, &names, captures, body)
            }
            _ => return Err(Error::new("E502", e.at, "unexpanded syntax encountered")),
        };
        Ok(code)
    }
    pub(super) fn curry(
        &mut self,
        types: &[Ty],
        names: &[String],
        captures: Vec<(String, String)>,
        mut body: String,
    ) -> String {
        for (i, t) in types.iter().enumerate().rev() {
            let arg = &names[i];
            let rust = self.rust_ty(t);
            let mut setup = String::new();
            if i > 0 {
                for n in names[..i - 1].iter().chain(captures.iter().map(|c| &c.0)) {
                    write!(setup, "let {n}={n}.clone();").unwrap()
                }
            } else {
                for (n, v) in &captures {
                    write!(setup, "let {n}={v};").unwrap()
                }
            }
            body = format!("{{{setup}Fun::new(move |{arg}:{rust}|{{{body}}})}}")
        }
        body
    }
}
