use super::*;
mod captures;
mod consumer;
use captures::{Captures, Known};
mod returns;
use Operand::Take;

type Scope = Map<String, Reg>;
struct Builder<'a> {
    w: &'a World,
    module: &'a mut Module,
    body: FunctionIr,
    current: Label,
    name: &'a str,
    closures: usize,
    callbacks: Known,
    inlining: bool,
    continuation: Option<(Label, Reg)>,
}

pub(super) fn compile(
    module: &mut Module,
    w: &World,
    name: &str,
    sig: &Ty,
    arms: &[Arm],
    captures: Captures,
    at: usize,
) -> Result<Vec<Reg>> {
    let arity = arms[0].args.len();
    let (args, result) = sig.split(arity);
    let mut b = Builder {
        w,
        module,
        name,
        current: 0,
        closures: 0,
        callbacks: Known::default(),
        inlining: false,
        continuation: None,
        body: FunctionIr {
            required_tails: Set::new(),
            schemes: Set::new(),
            bindings: Map::new(),
            signature: sig.clone(),
            arity,
            result,
            types: vec![],
            blocks: vec![Block::default()],
            at,
        },
    };
    let (env, mut actuals) = captures.open(&mut b);
    let inputs = args.into_iter().map(|t| b.param(0, t)).collect::<Vec<_>>();
    b.arms(arms, &inputs, &env)?;
    local_calls::eliminate(w, b.module, &mut b.body, &b.callbacks.captured)?;
    if !b.callbacks.captured.is_empty() {
        b.forward_loop_fields(&mut actuals);
    }
    returns::forward(&mut b.body)?;
    b.module.bodies.insert(name.into(), b.body);
    Ok(actuals)
}

impl Builder<'_> {
    fn arms(&mut self, arms: &[Arm], inputs: &[Reg], env: &Scope) -> Result<()> {
        for arm in arms {
            let next = self.block();
            let mut local = env.clone();
            for (p, &v) in arm.args.iter().zip(inputs) {
                self.pattern(p, v, &mut local, next, arm.body.at)?;
            }
            if let Some(g) = &arm.guard {
                let condition = self.expr(g, &local)?;
                self.check(Test::True, condition, next);
            }
            self.returned(&arm.body, &local)?;
            self.current = next;
            if arm.guard.is_none() && arm.args.iter().all(Pat::irrefutable) {
                break;
            }
        }
        self.end(End::Fail);
        Ok(())
    }

    fn binding(
        &mut self,
        p: &Pat,
        ann: &Option<Ty>,
        v: &Expr,
        env: &Scope,
        at: usize,
    ) -> Result<Scope> {
        let mut value = self.expr(v, env)?;
        if let Some(t) = ann
            && matches!(t, Ty::Fn(..))
        {
            value = self.widen(value, t, v.at);
        }
        let mut local = env.clone();
        self.pattern(p, value, &mut local, self.current, at)?;
        Ok(local)
    }

    fn output(&self) -> &Ty {
        self.continuation
            .map_or(&self.body.result, |(_, r)| &self.body.types[r])
    }

    fn return_value(&mut self, r: Reg) {
        self.end(match self.continuation {
            Some((target, _)) => End::Jump(Edge::new(target, vec![r])),
            None => End::Return(Take(r)),
        });
    }

    // A saturated anonymous match in return position can branch directly
    // in the caller. Arguments run once, before any pattern or guard. The
    // shared result type also keeps early returns in the right scope.
    fn returned(&mut self, e: &Expr, env: &Scope) -> Result<()> {
        crate::recurse(|| {
            match &e.node {
                Node::Let(p, ann, v, b) => {
                    let local = self.binding(p, ann, v, env, e.at)?;
                    return self.returned(b, &local);
                }
                Node::Unsafe(body) => return self.returned(body, env),
                _ => {}
            }
            if &e.ty == self.output()
                && let Some((arms, xs)) = e.immediate_match()
            {
                let inputs = self.args(xs, env)?;
                return self.arms(arms, &inputs, env);
            }
            let mut result = self.lower_expr(e, env)?;
            if matches!(self.output(), Ty::Forall(..))
                && !self.output().alpha_equivalent(&self.body.types[result])
            {
                result = self.emit(e.at, &self.output().clone(), Op::Quantify, vec![result]);
            }
            self.return_value(result);
            Ok(())
        })
    }

    fn block(&mut self) -> Label {
        let id = self.body.blocks.len();
        self.body.blocks.push(Block::default());
        id
    }
    fn param(&mut self, block: Label, t: Ty) -> Reg {
        let id = self.body.types.len();
        self.body.types.push(t);
        self.body.blocks[block].params.push(id);
        id
    }
    fn end(&mut self, end: End) {
        let block = &mut self.body.blocks[self.current];
        debug_assert!(matches!(block.end, End::Unset));
        block.end = end;
    }
    fn emit(&mut self, at: usize, ty: &Ty, op: Op, args: Vec<Reg>) -> Reg {
        let dst = self.body.types.len();
        self.body.types.push(ty.clone());
        if matches!(op, Op::Partial(_) | Op::Closure(_)) {
            self.callbacks.local.insert(
                dst,
                (self.current, self.body.blocks[self.current].code.len()),
            );
        }
        self.body.blocks[self.current].code.push(Instruction {
            at,
            dst,
            op,
            args: args.into_iter().map(Take).collect(),
            unused: false,
        });
        dst
    }
    fn check(&mut self, test: Test, x: Reg, no: Label) {
        let yes = self.block();
        self.end(End::Branch(
            test,
            Take(x),
            Edge::new(yes, vec![]),
            Edge::new(no, vec![]),
        ));
        self.current = yes;
    }
    fn pattern(&mut self, p: &Pat, x: Reg, env: &mut Scope, no: Label, at: usize) -> Result<()> {
        let (tag, ps) = match p {
            Pat::Bind(n) => {
                if n != "_" {
                    let source = n.strip_prefix("#local:").unwrap_or(n);
                    // Hygiene prefixes disambiguate bindings during expansion.
                    // Show the author's name, preserving underscores in it.
                    let source = source
                        .strip_prefix("#macro")
                        .and_then(|suffix| suffix.split_once('_'))
                        .filter(|(id, _)| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
                        .map_or(source, |(_, name)| name);
                    if !self.inlining && !source.starts_with('#') {
                        let position = (self.current, self.body.blocks[self.current].code.len());
                        self.body
                            .bindings
                            .entry(position)
                            .or_default()
                            .push(DebugBinding {
                                name: source.to_owned(),
                                reg: x,
                                at,
                            });
                    }
                    env.insert(n.clone(), x);
                }
                return Ok(());
            }
            Pat::Lit(s) => {
                self.check(Test::Literal(s.clone()), x, no);
                return Ok(());
            }
            Pat::Tuple(ps) => (None, ps),
            Pat::Tag(tag, ps) => {
                self.check(Test::Tag(tag.clone()), x, no);
                (Some(tag.clone()), ps)
            }
        };
        let types = fields(self.w, &self.body.types[x], tag.as_deref(), at)?;
        for (i, (child, t)) in ps.iter().zip(types).enumerate() {
            if !matches!(child,Pat::Bind(n) if n=="_") {
                let field = self.emit(at, &t, Op::Project(tag.clone(), i), vec![x]);
                self.pattern(child, field, env, no, at)?;
            }
        }
        Ok(())
    }
    fn expr(&mut self, e: &Expr, env: &Scope) -> Result<Reg> {
        crate::recurse(|| self.lower_expr(e, env))
    }
    fn lower_expr(&mut self, e: &Expr, env: &Scope) -> Result<Reg> {
        let (at, t) = (e.at, &e.ty);
        let (op, args) = match &e.node {
            Node::Var(n) => {
                if let Some(&v) = env.get(n) {
                    if &self.body.types[v] == t {
                        return Ok(v);
                    }
                    self.body.schemes.insert(v);
                    (Op::Instantiate, vec![v])
                } else {
                    return self.known(n, e, &[], env);
                }
            }
            Node::Lit(s) => (Op::Literal(s.clone()), vec![]),
            Node::Array(xs) => {
                let element = t.parts().1[0];
                let mut items = Vec::with_capacity(xs.len());
                for x in xs {
                    let v = self.expr(x, env)?;
                    items.push(self.widen(v, element, x.at));
                }
                (Op::Array, items)
            }
            Node::Vector(xs) => (Op::Vector, self.args(xs, env)?),
            Node::Tuple(xs) => {
                let Ty::Tuple(fields) = t else {
                    return Err(invalid(at, "tuple type expected"));
                };
                let args = xs
                    .iter()
                    .zip(fields)
                    .map(|(x, field)| self.argument(x, field, env))
                    .collect::<Result<_>>()?;
                (Op::Tuple, args)
            }
            Node::Op(op, l, r) => {
                let a = self.expr(l, env)?;
                if matches!(op.as_str(), "&&" | "||" | "orelse") {
                    return self.short(op, a, r, env, t);
                }
                (Op::Binary(op.clone()), vec![a, self.expr(r, env)?])
            }
            Node::Let(p, ann, v, b) => {
                let local = self.binding(p, ann, v, env, at)?;
                return self.expr(b, &local);
            }
            Node::Try(x) => return self.propagate(x, t, env),
            Node::Unsafe(x) => return self.expr(x, env),
            Node::Lambda(arms) => return self.lambda(e, arms, env),
            Node::Call(f, xs) => {
                if let Node::Var(n) = &f.node
                    && !env.contains_key(n)
                {
                    return self.known(n, f, xs, env);
                }
                let callee = self.expr(f, env)?;
                return self.apply(callee, xs, env);
            }
            Node::Macro(n, xs) if n == "eval" && self.module.constant => {
                return self.expr(&xs[0], env);
            }
            Node::Macro(n, xs) => {
                let op = match n.as_str() {
                    "pack" => {
                        let [class, value] = xs.as_slice() else {
                            return Err(invalid(at, "invalid protocol pack"));
                        };
                        let Node::Var(class) = &class.node else {
                            return Err(invalid(at, "missing protocol"));
                        };
                        Op::Pack(Dictionary::new(self.w, class, &value.ty, at)?)
                    }
                    "typeName" => Op::TypeName,
                    _ => return Err(invalid(at, "unexpected intrinsic")),
                };
                (
                    op,
                    vec![self.expr(
                        xs.last().ok_or_else(|| invalid(at, "missing operand"))?,
                        env,
                    )?],
                )
            }
            _ => return Err(invalid(at, "unexpanded syntax")),
        };
        Ok(self.emit(at, t, op, args))
    }
    fn widen(&mut self, v: Reg, ty: &Ty, at: usize) -> Reg {
        if self.body.types[v] == *ty {
            v
        } else {
            self.emit(at, ty, Op::Widen, vec![v])
        }
    }
    fn args(&mut self, xs: &[Expr], env: &Scope) -> Result<Vec<Reg>> {
        xs.iter().map(|x| self.expr(x, env)).collect()
    }
    fn known(&mut self, n: &str, f: &Expr, xs: &[Expr], env: &Scope) -> Result<Reg> {
        let s = &self.w.names[n];
        let evidence = if matches!(s.origin, Origin::Method) {
            let class = &s.bounds[0].0;
            if f.ty.dynamic_receiver(class) {
                Evidence::Dynamic(class.clone())
            } else if let Some(key) = self.w.method(n, &f.ty) {
                Evidence::Static(key)
            } else {
                Evidence::Parameter(class.clone())
            }
        } else {
            Evidence::Ordinary
        };
        // A method dictionary can hold a function that returns another function.
        // Stop at the first arrow when its implementation is not statically known.
        let arity = match &evidence {
            Evidence::Parameter(_) | Evidence::Dynamic(_) => 1,
            Evidence::Static(k) if k != "#map_array" => {
                self.w
                    .names
                    .get(k)
                    .ok_or_else(|| Error::new("E610", f.at, format!("missing method body {k}")))?
                    .arity
            }
            _ => s.arity,
        };
        let k = arity.min(xs.len());
        let (inputs, out) = f.ty.split(k);
        let callee = Callee {
            name: n.into(),
            signature: f.ty.clone(),
            evidence,
        };
        let op = if k < arity {
            Op::Partial(callee)
        } else if matches!(s.origin, Origin::Constructor(_)) {
            Op::Construct {
                tag: n.into(),
                reuse: None,
            }
        } else {
            Op::Direct(callee)
        };
        let args = xs[..k]
            .iter()
            .zip(&inputs)
            .map(|(x, ty)| self.argument(x, ty, env))
            .collect::<Result<Vec<_>>>()?;
        let v = if let Op::Direct(call) = &op
            && let Some(value) = self.consumer(call, &args, f.at)?
        {
            value
        } else {
            self.emit(f.at, &out, op, args)
        };
        self.apply(v, &xs[k..], env)
    }
    fn argument(&mut self, x: &Expr, ty: &Ty, env: &Scope) -> Result<Reg> {
        if matches!(ty, Ty::Forall(..)) && ty.alpha_equivalent(&x.ty) {
            return self.expr(x, env);
        }
        if matches!(ty, Ty::Forall(_,body) if !matches!(**body,Ty::Fn(..))) {
            if let Node::Var(n) = &x.node
                && let Some(&r) = env.get(n)
                && matches!(&self.body.types[r], Ty::Forall(..))
                && self
                    .w
                    .solver
                    .isolated()
                    .check_argument(ty, &self.body.types[r], Set::new(), x.at)
                    .is_ok()
            {
                return Ok(r);
            }
            let raw = self.expr(x, env)?;
            return Ok(self.emit(x.at, ty, Op::Quantify, vec![raw]));
        }
        self.expr(x, env)
    }
    fn apply(&mut self, mut callee: Reg, xs: &[Expr], env: &Scope) -> Result<Reg> {
        for x in xs {
            let (inputs, out) = self.body.types[callee].split(1);
            let arg = self.argument(x, &inputs[0], env)?;
            callee = self.emit(x.at, &out, Op::Apply, vec![callee, arg]);
        }
        Ok(callee)
    }
    fn short(&mut self, op: &str, x: Reg, r: &Expr, env: &Scope, result_ty: &Ty) -> Result<Reg> {
        let rhs = self.block();
        let join = self.block();
        let result = self.param(join, result_ty.clone());
        if op == "orelse" {
            self.check(Test::Tag("Some".into()), x, rhs);
            let inner = self.body.types[x].parts().1[0].clone();
            let value = self.emit(r.at, &inner, Op::Project(Some("Some".into()), 0), vec![x]);
            let value = self.widen(value, result_ty, r.at);
            self.end(End::Jump(Edge::new(join, vec![value])));
        } else {
            let mut yes = Edge::new(rhs, vec![]);
            let mut no = Edge::new(join, vec![x]);
            if op == "||" {
                std::mem::swap(&mut yes, &mut no)
            }
            self.end(End::Branch(Test::True, Take(x), yes, no));
        }
        self.current = rhs;
        let value = self.expr(r, env)?;
        let value = self.widen(value, result_ty, r.at);
        self.end(End::Jump(Edge::new(join, vec![value])));
        self.current = join;
        Ok(result)
    }
    fn propagate(&mut self, x: &Expr, t: &Ty, env: &Scope) -> Result<Reg> {
        let value = self.expr(x, env)?;
        let failed = self.block();
        let (success, failure) = if x.ty.root() == "Option" {
            ("Some", "None")
        } else {
            ("Ok", "Err")
        };
        self.check(Test::Tag(success.into()), value, failed);
        let passed = self.current;
        self.current = failed;
        let out = self.output().clone();
        let args = if failure == "Err" {
            let unexpected = self.block();
            self.check(Test::Tag(failure.into()), value, unexpected);
            self.body.blocks[unexpected].end = End::Fail;
            vec![self.emit(
                x.at,
                x.ty.parts().1[0],
                Op::Project(Some(failure.into()), 0),
                vec![value],
            )]
        } else {
            vec![]
        };
        let err = self.emit(
            x.at,
            &out,
            Op::Construct {
                tag: failure.into(),
                reuse: None,
            },
            args,
        );
        self.return_value(err);
        self.current = passed;
        Ok(self.emit(x.at, t, Op::Project(Some(success.into()), 0), vec![value]))
    }
    fn lambda(&mut self, e: &Expr, arms: &[Arm], env: &Scope) -> Result<Reg> {
        let captures = Captures::collect(self, e, env);
        let key = format!("{}$lambda{}", self.name, self.closures);
        self.closures += 1;
        let args = compile(self.module, self.w, &key, &e.ty, arms, captures, e.at)?;
        let child = &self.module.bodies[&key];
        for (actual, formal) in args.iter().zip(&child.blocks[0].params) {
            if child.schemes.contains(formal) {
                self.body.schemes.insert(*actual);
            }
        }
        Ok(self.emit(e.at, &e.ty, Op::Closure(key), args))
    }
}

pub(crate) fn free_names(e: &Expr) -> Set<String> {
    let mut names = Set::new();
    references(e, &Set::new(), &mut names);
    names
}
fn references(e: &Expr, bound: &Set<String>, free: &mut Set<String>) {
    let extend = |ps: &[Pat]| {
        let mut names = vec![];
        for p in ps {
            p.names(&mut names)
        }
        bound.iter().cloned().chain(names).collect()
    };
    match &e.node {
        Node::Var(n) if !bound.contains(n) => {
            free.insert(n.clone());
        }
        Node::Let(p, _, x, b) => {
            references(x, bound, free);
            references(b, &extend(std::slice::from_ref(p)), free);
        }
        Node::Lambda(arms) => {
            for a in arms {
                let locals = extend(&a.args);
                for x in a.guard.iter().chain([&a.body]) {
                    references(x, &locals, free)
                }
            }
        }
        Node::Macro(n, xs) if n == "pack" => references(&xs[1], bound, free),
        _ => {
            for x in e.children() {
                references(x, bound, free)
            }
        }
    }
}
