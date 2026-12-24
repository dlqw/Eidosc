use super::*;
impl Parser<'_> {
    pub(super) fn formals(&mut self) -> Result<Vec<Pat>> {
        self.expect("(")?;
        Ok(unit_if_empty(self.list(")", |p| Ok(Pat::Bind(p.id()?)))?))
    }
    fn pat(&mut self) -> Result<Pat> {
        self.nested(|p| {
            if p.eat("(") {
                return Ok(Pat::Tuple(p.list(")", Self::pat)?));
            }
            if p.eat("-") {
                if !p.peek().starts_with(|c: char| c.is_ascii_digit()) {
                    return p.err("E001", "expected a negative numeric literal");
                }
                return Ok(Pat::Lit(format!("-{}", p.take())));
            }
            if literal(p.peek()) {
                return Ok(Pat::Lit(p.take().into()));
            }
            let n = p.path()?;
            if upper(&n) {
                let args = if p.eat("(") {
                    p.list(")", Self::pat)?
                } else {
                    vec![]
                };
                Ok(Pat::Tag(n, args))
            } else {
                Ok(Pat::Bind(n))
            }
        })
    }
    pub(super) fn arms(&mut self) -> Result<Vec<Arm>> {
        self.expect("{")?;
        let arms = self.list("}", |p| {
            let start = p.pos;
            p.expect("(")?;
            let args = unit_if_empty(p.list(")", Self::pat)?);
            let from = p.at();
            let guard = if p.eat("if") {
                p.expect("(")?;
                let x = p.expr()?;
                p.expect(")")?;
                Some(x)
            } else {
                None
            };
            p.expect("=>")?;
            let body = p.expr()?;
            p.scope(start, &args, from);
            Ok(Arm { args, guard, body })
        })?;
        let Some(first) = arms.first() else {
            return self.err("E102", "empty match");
        };
        if arms.iter().any(|a| a.args.len() != first.args.len()) {
            return self.err(
                "E101",
                "all branches must bind the same number of arguments",
            );
        }
        Ok(arms)
    }
    pub(super) fn block(&mut self) -> Result<Expr> {
        self.expect("{")?;
        let mut bindings = vec![];
        while self.next() == ":=" || self.next() == ":" || self.peek() == "(" {
            let save = self.pos;
            let Ok(pat) = self.pat() else {
                self.pos = save;
                break;
            };
            let ann = if self.eat(":") {
                let t = self.ty()?;
                self.expect("=")?;
                Some(t)
            } else if self.eat(":=") {
                None
            } else {
                self.pos = save;
                break;
            };
            let v = self.expr()?;
            self.expect(";")?;
            bindings.push((pat, ann, v, save, self.at()));
        }
        let body = self.expr()?;
        self.expect("}")?;
        Ok(bindings
            .into_iter()
            .rev()
            .fold(body, |b, (p, t, v, start, from)| {
                self.scope(start, std::slice::from_ref(&p), from);
                Expr::new(v.at, Node::Let(p, t, B::new(v), B::new(b)))
            }))
    }
    pub(super) fn expr(&mut self) -> Result<Expr> {
        self.prec(0)
    }
    fn prec(&mut self, min: u8) -> Result<Expr> {
        self.nested(|p| {
            let mut x = p.atom()?;
            let mut compared = false;
            loop {
                let at = p.at();
                if p.eat("(") {
                    let mut args = p.list(")", Self::expr)?;
                    if args.is_empty() {
                        args.push(Expr::new(at, Node::Tuple(vec![])))
                    }
                    x = x.call(args);
                    continue;
                }
                if p.eat(".") {
                    let f = Expr::var(at, p.id()?);
                    p.expect("(")?;
                    let mut args = p.list(")", Self::expr)?;
                    let tmp = format!("#source{at}");
                    args.push(Expr::var(at, &tmp));
                    x = x.bind(Pat::Bind(tmp), f.call(args));
                    continue;
                }
                if p.eat("with") {
                    p.expect("{")?;
                    let mut seen = std::collections::BTreeSet::new();
                    let edits = p.list("}", |p| {
                        let pos = p.at();
                        let name = p.id()?;
                        if !seen.insert(name.clone()) {
                            return Err(Error::new("E001", pos, "duplicate field in update"));
                        }
                        p.expect("=")?;
                        Ok((name, pos, p.expr()?))
                    })?;
                    if edits.is_empty() {
                        return Err(Error::new("E001", at, "expected a field in update"));
                    }
                    x = Expr::new(at, Node::Update(B::new(x), edits));
                    continue;
                }
                if p.eat("?") {
                    x = Expr::new(at, Node::Try(B::new(x)));
                    continue;
                }
                let n = match p.peek() {
                    "orelse" => 1,
                    "||" => 2,
                    "&&" => 3,
                    "==" | "!=" | "<" | ">" | "<=" | ">=" => 4,
                    "+" | "-" => 5,
                    "*" | "/" | "%" => 6,
                    _ => break,
                };
                if n < min {
                    break;
                }
                if n == 4 {
                    if compared {
                        return p.err("E001", "comparison operators do not chain");
                    }
                    compared = true;
                }
                let op = p.take();
                let y = p.prec(n + u8::from(n != 1))?;
                x = Expr::new(at, Node::Op(op.into(), B::new(x), B::new(y)));
            }
            Ok(x)
        })
    }
    fn atom(&mut self) -> Result<Expr> {
        let at = self.at();
        let node = match self.peek() {
            "{" => return self.block(),
            "(" => {
                self.take();
                let mut xs = self.list(")", Self::expr)?;
                if xs.len() == 1 {
                    return Ok(xs.remove(0));
                }
                Node::Tuple(xs)
            }
            "[" => {
                self.take();
                Node::Array(self.list("]", Self::expr)?)
            }
            "match" => {
                self.take();
                if self.eat("(") {
                    let values = self.list(")", Self::expr)?;
                    if values.is_empty() {
                        return self.err("E001", "match requires an input");
                    }
                    return Ok(Expr::new(at, Node::Lambda(self.arms()?)).call(values));
                }
                Node::Lambda(self.arms()?)
            }
            "fn" => {
                self.take();
                let start = self.pos;
                let args = self.formals()?;
                let from = self.at();
                let body = self.block()?;
                self.scope(start, &args, from);
                return Ok(Expr::lambda(at, args, body));
            }
            "unsafe" => {
                self.take();
                Node::Unsafe(B::new(self.block()?))
            }
            "quote" => {
                self.take();
                Node::Quote(B::new(self.block()?))
            }
            "$" => {
                self.take();
                Node::Splice(self.id()?)
            }
            "@" => {
                self.take();
                let name = self.path()?;
                if self.peek() == "{" {
                    return Ok(Expr::new(at, Node::Macro(name, vec![self.group()?])));
                }
                self.expect("(")?;
                Node::Macro(name, self.list(")", Self::expr)?)
            }
            "-" => {
                self.take();
                if self.peek().starts_with(|c: char| c.is_ascii_digit()) {
                    Node::Lit(format!("-{}", self.take()))
                } else {
                    Node::Op(
                        "-".into(),
                        B::new(Expr::new(at, Node::Lit("0".into()))),
                        B::new(self.prec(7)?),
                    )
                }
            }
            s if literal(s) => Node::Lit(self.take().into()),
            _ => {
                let start = self.pos;
                let name = self.path()?;
                if self.eat("=>") {
                    let args = vec![Pat::Bind(name)];
                    let from = self.at();
                    let body = self.expr()?;
                    self.scope(start, &args, from);
                    return Ok(Expr::lambda(at, args, body));
                }
                Node::Var(name)
            }
        };
        Ok(Expr::new(at, node))
    }
}
