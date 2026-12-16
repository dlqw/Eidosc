use super::*;

#[derive(Default)]
struct Tests {
    checks: Vec<String>,
    locals: String,
}
impl Native<'_> {
    fn pattern(
        &mut self,
        p: &Pat,
        t: &Ty,
        place: String,
        env: &mut Env,
        tests: &mut Tests,
    ) -> Result<()> {
        match p {
            Pat::Bind(n) if n != "_" => {
                let id = self.fresh();
                write!(tests.locals, "let {id}=(*({place})).clone();").unwrap();
                env.schemes.remove(n);
                if matches!(t, Ty::Forall(..)) {
                    env.schemes.insert(n.clone(), t.clone());
                }
                env.polymorphic.remove(n);
                env.values.insert(n.clone(), id);
                env.last.insert(n.clone());
            }
            Pat::Bind(_) => {}
            Pat::Lit(x) => {
                let literal = fixed_literal(t, x).unwrap_or_else(|| x.clone());
                tests.checks.push(format!("*({place}) == {literal}"));
            }
            Pat::Tuple(ps) => {
                let Ty::Tuple(fields) = t else {
                    return Err(Error::new("E600", 0, "tuple layout unavailable"));
                };
                for (i, (p, t)) in ps.iter().zip(fields).enumerate() {
                    let suffix = if matches!(t, Ty::Forall(..)) {
                        ".0"
                    } else {
                        ""
                    };
                    self.pattern(p, t, format!("&({place}).{i}{suffix}"), env, tests)?
                }
            }
            Pat::Tag(tag, ps) => {
                let data = &self.w.data[t.root()];
                let fs = &data
                    .variants
                    .iter()
                    .find(|(v, _)| v == label(tag))
                    .unwrap()
                    .1;
                let fields = FieldLayout::new(data, t).fields(self.w, fs);
                let (path, recursive) = self.variant(t, tag);
                let ids = ps.iter().map(|_| self.fresh()).collect::<Vec<_>>();
                let lhs = if ps.is_empty() && path == "None" {
                    path
                } else {
                    format!("{path}({})", ids.join(","))
                };
                let place = if recursive {
                    format!("&**({place})")
                } else {
                    place
                };
                tests.checks.push(format!("let {lhs} = {place}"));
                for ((p, ty), id) in ps.iter().zip(&fields).zip(ids) {
                    self.pattern(p, ty, id, env, tests)?
                }
            }
        }
        Ok(())
    }
    pub(super) fn branches(
        &mut self,
        arms: &[Arm],
        params: &[Ty],
        names: &[String],
        base: &Env,
        key: Option<(&str, &Ty)>,
        output: &Ty,
    ) -> Result<String> {
        let ctx = Tail {
            key,
            output,
            arity: names.len(),
            aliases: Map::new(),
        };
        let (cases, tail) = self.branch_cases(arms, params, names, base, &ctx)?;
        if !tail {
            return Ok(cases);
        }
        let state = tuple(names.iter().cloned());
        Ok(format!(
            "let mut state={state};loop{{let {state}=state;{cases}}}"
        ))
    }

    fn branch_cases(
        &mut self,
        arms: &[Arm],
        params: &[Ty],
        names: &[String],
        base: &Env,
        ctx: &Tail<'_>,
    ) -> Result<(String, bool)> {
        let mut tail = false;
        let mut cases = String::new();
        for a in arms {
            let mut env = base.clone();
            let mut tests = Tests::default();
            // Whole-argument bindings transfer the original owner on the taken edge.
            // A failing guard only borrows it, so later rows can still match.
            let mut transferred = Set::new();
            for ((p, t), name) in a.args.iter().zip(params).zip(names) {
                if let Pat::Bind(n) = p
                    && n != "_"
                {
                    env.schemes.remove(n);
                    env.polymorphic.remove(n);
                    if matches!(t, Ty::Forall(..)) {
                        env.schemes.insert(n.clone(), t.clone());
                    }
                    env.values.insert(n.clone(), name.clone());
                    env.last.insert(n.clone());
                    transferred.insert(name);
                } else {
                    self.pattern(p, t, format!("&{name}"), &mut env, &mut tests)?
                }
            }
            let check = if tests.checks.is_empty() {
                "true".to_string()
            } else {
                tests.checks.join(" && ")
            };
            write!(cases, "if {check}{{{}", tests.locals).unwrap();
            let guard = if let Some(g) = &a.guard {
                let mut borrowed = env.clone();
                borrowed.last.clear();
                self.expr(g, &mut borrowed)?
            } else {
                "true".into()
            };
            write!(cases, "if {guard}{{").unwrap();
            let reuse = self.reusable(a, params);
            for (i, name) in names.iter().enumerate() {
                if Some(i) != reuse && !transferred.contains(name) {
                    write!(cases, "drop({name});").unwrap()
                }
            }
            if let Some(i) = reuse {
                let Node::Call(f, args) = &a.body.node else {
                    unreachable!()
                };
                let Node::Var(tag) = &f.node else {
                    unreachable!()
                };
                let data = self.variant(&a.body.ty, tag).0;
                let fields = join(self.args(args, &env)?);
                write!(cases, "return {}.reuse({data}({fields}));", names[i]).unwrap()
            } else {
                let mut inner = ctx.clone();
                if !inner.aliases.is_empty() {
                    let mut bound = Vec::new();
                    for p in &a.args {
                        p.names(&mut bound);
                    }
                    for name in bound {
                        inner.aliases.remove(&name);
                    }
                }
                let (body, repeats) = self.tail(&a.body, &mut env, inner)?;
                tail |= repeats;
                cases.push_str(&body)
            }
            cases.push_str("}}")
        }
        cases.push_str("unreachable!(\"checked pattern matrix\")");
        Ok((cases, tail))
    }
    fn reusable(&self, a: &Arm, params: &[Ty]) -> Option<usize> {
        let Node::Call(f, args) = &a.body.node else {
            return None;
        };
        let Node::Var(tag) = &f.node else { return None };
        if !matches!(self.w.names.get(tag)?.origin, Origin::Constructor(_))
            || !self.w.data.get(a.body.ty.root())?.recursive
        {
            return None;
        }
        if args.iter().any(has_call) {
            return None;
        }
        a.args
            .iter()
            .zip(params)
            .position(|(p, t)| matches!(p,Pat::Tag(v,_) if v==tag) && *t == a.body.ty)
    }
    fn tail(&mut self, mut e: &Expr, env: &mut Env, ctx: Tail<'_>) -> Result<(String, bool)> {
        let Tail {
            key,
            output,
            arity,
            mut aliases,
        } = ctx;
        // Only the IR proof permits us to omit a syntactic partial
        // application. Store its evaluated arguments at the binding site.
        let proven = key.is_some_and(|(name, _)| {
            self.ir
                .bodies
                .get(name)
                .is_some_and(|body| !body.required_tails.is_empty())
        });
        let mut code = String::new();
        while let Node::Let(p, _, value, body) = &e.node {
            if proven
                && let Pat::Bind(n) = p
                && let Some(parts) = recursive_args(value, key, &aliases)
                && parts.saved.len() + parts.args.len() < arity
            {
                let mut saved = parts.saved;
                let scope = env.before(std::slice::from_ref(body));
                for expr in self.args(&parts.args, &scope)? {
                    let id = self.fresh();
                    write!(code, "let {id}={expr};").unwrap();
                    saved.push(id);
                }
                aliases.insert(n.clone(), saved);
            } else {
                let mut bound = vec![];
                p.names(&mut bound);
                for name in bound {
                    aliases.remove(&name);
                }
                code.push_str(&self.binding(p, value, body, env)?);
            }
            e = body;
        }
        if let Some((_, sig)) = key
            && let Some((arms, args)) = e.immediate_match()
            && sig.split(arity).1 == e.ty
        {
            let types = args.iter().map(|x| x.ty.clone()).collect::<Vec<_>>();
            let names = args.iter().map(|_| self.fresh()).collect::<Vec<_>>();
            // The body can still use any outer binding after argument
            // evaluation. Its own bindings shadow captured aliases.
            let mut borrowed = env.clone();
            borrowed.last.clear();
            for (name, value) in names.iter().zip(self.args(args, &borrowed)?) {
                write!(code, "let {name}={value};").unwrap();
            }
            let nested = Tail {
                key,
                output,
                arity,
                aliases,
            };
            let (cases, repeats) =
                crate::recurse(|| self.branch_cases(arms, &types, &names, env, &nested))?;
            code.push_str(&cases);
            return Ok((code, repeats));
        }
        if let Some(mut parts) = recursive_args(e, key, &aliases)
            && parts.saved.len() + parts.args.len() == arity
        {
            parts.saved.extend(self.args(&parts.args, env)?);
            write!(code, "state={};continue;", tuple(parts.saved)).unwrap();
            return Ok((code, true));
        }
        let value = if matches!(output, Ty::Forall(..)) {
            self.package(output, e, env)?
        } else {
            self.expr(e, env)?
        };
        write!(code, "return {value};").unwrap();
        Ok((code, false))
    }
}

#[derive(Clone)]
struct Tail<'a> {
    output: &'a Ty,
    key: Option<(&'a str, &'a Ty)>,
    arity: usize,
    aliases: Map<String, Vec<String>>,
}
struct Recurrence {
    saved: Vec<String>,
    args: Vec<Expr>,
}
fn recursive_args(
    e: &Expr,
    key: Option<(&str, &Ty)>,
    aliases: &Map<String, Vec<String>>,
) -> Option<Recurrence> {
    let (name, ty) = key?;
    let mut callee = e;
    let mut groups = vec![];
    while let Node::Call(f, args) = &callee.node {
        groups.push(args);
        callee = f;
    }
    let Node::Var(n) = &callee.node else {
        return None;
    };
    let saved = if n == name && &callee.ty == ty {
        vec![]
    } else {
        aliases.get(n)?.clone()
    };
    Some(Recurrence {
        saved,
        args: groups.into_iter().rev().flatten().cloned().collect(),
    })
}

fn has_call(x: &Expr) -> bool {
    matches!(x.node, Node::Call(..) | Node::Try(_)) || x.children().into_iter().any(has_call)
}
