//! Test-only tree evaluator for differential checks of lowering.
use super::*;
pub(super) fn reference(world: &World, entry: &str) -> Result<String> {
    let mut m = Machine::new(world, false);
    let f = world
        .names
        .get(entry)
        .ok_or_else(|| Error::new("E200", 0, "unknown entry"))?;
    let (inputs, t) = f.ty.split(1);
    if inputs != [Ty::unit()] || f.arity != 1 {
        return Err(Error::new("E201", 0, "entry must accept ()"));
    }
    let value = finish(m.invoke(
        Target::Global(entry.into()),
        vec![Value::Product(vec![])],
        0,
        &t,
    ))?;
    if t != Ty::unit() {
        m.output
            .lock()
            .unwrap()
            .push_str(&format!("{}\n", display::Public(&value, m.world)))
    }
    Ok(Arc::into_inner(m.output).unwrap().into_inner().unwrap())
}
fn pattern(p: &Pat, v: &Value, env: &mut Env) -> bool {
    match (p, v) {
        (Pat::Bind(n), _) => {
            if n != "_" {
                env.insert(n.clone(), v.clone());
            }
            true
        }
        (Pat::Lit(s), _) => *s == v.to_string(),
        (Pat::Tuple(ps), Value::Product(xs)) => ps.iter().zip(xs).all(|(p, x)| pattern(p, x, env)),
        (Pat::Tag(tag, ps), Value::Tag(n, fields)) => {
            n == tag
                && ps
                    .iter()
                    .zip(fields.iter())
                    .all(|(p, x)| pattern(p, x, env))
        }
        _ => false,
    }
}

impl Machine<'_> {
    fn eval(&mut self, x: &Expr, env: &Env) -> Flow<Value> {
        if self.depth >= EVALUATION_DEPTH {
            return Err(Exit::Error(Error::new(
                "E503",
                x.at,
                format!("evaluation depth exceeds {EVALUATION_DEPTH}"),
            )));
        }
        self.step_budget(x.at, 1)?;
        self.depth += 1;
        let value = crate::recurse(|| self.step(x, env));
        self.depth -= 1;
        value
    }
    fn step(&mut self, x: &Expr, env: &Env) -> Flow<Value> {
        use Value::*;
        let at = x.at;
        let t = &x.ty;
        match &x.node {
            Node::Var(n) => {
                if let Some(v) = env.get(n) {
                    return Ok(v.clone());
                }
                let sym = self
                    .world
                    .names
                    .get(n)
                    .ok_or_else(|| fault(at, "free variable in constant expression"))?;
                if sym.arity == 0 {
                    return Ok(Value::tag(n, vec![]));
                }
                let key = if matches!(sym.origin, Origin::Method) {
                    self.world.method(n, t).unwrap_or_else(|| n.clone())
                } else {
                    n.clone()
                };
                Ok(Function(Target::Global(key), vec![]))
            }
            Node::Lit(s) => Value::lit(s, t, at),
            Node::Tuple(xs) => Ok(Product(
                xs.iter().map(|a| self.eval(a, env)).collect::<Flow<_>>()?,
            )),
            Node::Vector(xs) => Ok(Vector(
                xs.iter().map(|a| self.eval(a, env)).collect::<Flow<_>>()?,
            )),
            Node::Array(xs) => Ok(Array(Arc::new(
                xs.iter().map(|a| self.eval(a, env)).collect::<Flow<_>>()?,
            ))),
            Node::Op(op, l, r) => {
                let a = self.eval(l, env)?;
                match (op.as_str(), &a) {
                    ("orelse", Tag(n, xs)) => {
                        if n == "Some" {
                            Ok(xs[0].clone())
                        } else {
                            self.eval(r, env)
                        }
                    }
                    ("&&", Bool(false)) | ("||", Bool(true)) => Ok(a),
                    _ => value::binary(op, a, self.eval(r, env)?, &l.ty, at, self),
                }
            }
            Node::Let(p, _, v, b) => {
                let mut inner = env.clone();
                let value = self.eval(v, env)?;
                if !pattern(p, &value, &mut inner) {
                    return Err(fault(at, "binding failed"));
                }
                self.eval(b, &inner)
            }
            Node::Try(v) => {
                let value = self.eval(v, env)?;
                if let Tag(n, xs) = &value
                    && matches!(n.as_str(), "Some" | "Ok")
                {
                    return Ok(xs[0].clone());
                }
                Err(Exit::Return(value))
            }
            Node::Call(f, args) => {
                let mut callee = self.eval(f, env)?;
                let mut result = &f.ty;
                for arg in args {
                    if let Ty::Fn(_, _, out) = result {
                        result = out
                    }
                    let v = self.eval(arg, env)?;
                    callee = self.apply(callee, v, at, result)?
                }
                Ok(callee)
            }
            Node::Lambda(arms) => Ok(Function(
                Target::Anonymous(Arc::new(arms.clone()), Arc::new(env.clone())),
                vec![],
            )),
            Node::Macro(n, args) => {
                let a = args.last().unwrap();
                let v = self.eval(a, env)?;
                match n.as_str() {
                    "pack" if a.ty == *t => Ok(v),
                    "pack" => Ok(Pack(Box::new(v), Arc::new(a.ty.clone()))),
                    "eval" => Ok(v),
                    "typeName" => Ok(Text(a.ty.to_string().into())),
                    _ => Err(fault(at, "unexpanded macro in evaluator")),
                }
            }
            _ => Err(fault(
                at,
                "unsafe or syntax operation unavailable in evaluator",
            )),
        }
    }
    pub(super) fn invoke(
        &mut self,
        target: Target,
        args: Vec<Value>,
        at: usize,
        t: &Ty,
    ) -> Flow<Value> {
        let result = match target {
            Target::Code(code) => self.invoke_code(code, args, at),
            Target::Anonymous(arms, env) => self.branches(&arms, args, &env, at, None),
            Target::Global(n) => {
                if n == "#map_array" {
                    return self.builtin(&n, args, t, at);
                }
                match &self.world.names[&n].origin {
                    Origin::Function => {
                        let Body::Arms(arms) = &self.world.functions[&n].body else {
                            unreachable!()
                        };
                        self.branches(arms, args, &Env::new(), at, Some(&n))
                    }
                    Origin::Method => {
                        let mut args = args;
                        let mut index = 0;
                        if n == "map" {
                            index = 1
                        }
                        if let Value::Pack(x, _) = &args[index] {
                            args[index] = *x.clone()
                        }
                        let head = match &args[index] {
                            Value::Tag(tag, _) => {
                                if let Origin::Constructor(name) = &self.world.names[tag].origin {
                                    name.clone()
                                } else {
                                    unreachable!()
                                }
                            }
                            Value::Array(_) if n == "map" => {
                                return self.builtin("#map_array", args, t, at);
                            }
                            Value::Int(_, int) | Value::Wide(_, int) => {
                                format!("{}{}", if int.signed { 'i' } else { 'u' }, int.bits)
                            }
                            Value::Bool(_) => "bool".into(),
                            Value::Text(_) => "Text".into(),
                            _ => return Err(fault(at, "cannot resolve method in evaluator")),
                        };
                        let implementation = self
                            .world
                            .instances
                            .iter()
                            .position(|i| {
                                i.target.root() == head
                                    && i.methods.iter().any(|m| m.head.name == n)
                            })
                            .ok_or_else(|| fault(at, "missing method"))?;
                        self.invoke(
                            Target::Global(format!("#{implementation}:{n}")),
                            args,
                            at,
                            t,
                        )
                    }
                    Origin::Constructor(_) => Ok(Value::tag(&n, args)),
                    Origin::Builtin => self.builtin(&n, args, t, at),
                    Origin::Foreign => Err(fault(at, "foreign calls require native compilation")),
                }
            }
        };
        match result {
            Err(Exit::Return(value)) => Ok(value),
            x => x,
        }
    }
    fn branches(
        &mut self,
        arms: &[Arm],
        mut args: Vec<Value>,
        env: &Env,
        at: usize,
        owner: Option<&str>,
    ) -> Flow<Value> {
        'tail: loop {
            for arm in arms {
                let mut inner = env.clone();
                if !arm
                    .args
                    .iter()
                    .zip(&args)
                    .all(|(p, v)| pattern(p, v, &mut inner))
                {
                    continue;
                }
                if let Some(g) = &arm.guard
                    && !matches!(self.eval(g, &inner)?, Value::Bool(true))
                {
                    continue;
                }
                let mut body = &arm.body;
                while let Node::Let(p, _, v, next) = &body.node {
                    self.step_budget(body.at, 1)?;
                    let value = self.eval(v, &inner)?;
                    if !pattern(p, &value, &mut inner) {
                        return Err(fault(body.at, "binding failed"));
                    }
                    body = next
                }
                if let Node::Call(f, xs) = &body.node
                    && let Node::Var(n) = &f.node
                    && Some(n.as_str()) == owner
                    && !inner.contains_key(n)
                    && xs.len() == args.len()
                {
                    // The trampoline bypasses eval for the call and callee.
                    self.step_budget(body.at, 2)?;
                    args = xs
                        .iter()
                        .map(|x| self.eval(x, &inner))
                        .collect::<Flow<_>>()?;
                    continue 'tail;
                }
                return self.eval(body, &inner);
            }
            return Err(fault(at, "non-exhaustive function"));
        }
    }
}
