//! Syntax constructors accept handles supplied by the evaluator. A string
//! cannot create an identifier or bypass the caller's constructor visibility.
use super::*;
use crate::world::Origin;
use declaration::{items, pair};

impl Host<'_> {
    pub(super) fn build(&mut self, op: &str, args: &[Value]) -> Result<Value> {
        let node = match (op, args) {
            ("Syntax.integer", [Value::Int(n, _)]) => Node::Lit(n.to_string()),
            ("Syntax.text", [Value::Text(s)]) => Node::Lit(parse::encode_text(s)),
            ("Syntax.fresh", [_]) => {
                *self.bindings += 1;
                Node::Var(format!("#fresh{}", self.bindings))
            }
            ("Syntax.tuple", [values]) => Node::Tuple(self.expressions(values)?),
            ("Syntax.call", [Value::Syntax(f), values]) => {
                let args = self.expressions(values)?;
                if args.is_empty() {
                    return Ok(Value::Syntax(f.clone()));
                }
                self.generated.tree(f, self.at)?;
                Node::Call(Box::new(f.as_ref().clone()), args)
            }
            ("Syntax.cases", [arms]) => Node::Lambda(self.cases(arms)?),
            ("Syntax.variants", [site, ty]) => {
                let at = self.position(site)?;
                return reflect::applied(
                    self.declarations,
                    self.caller,
                    &declaration::field(ty, at)?,
                    at,
                    self.origin,
                    self.generated,
                );
            }
            // This historical parser accepts only unannotated fields.
            // Validate the field handle for every reflection operation.
            ("Syntax.jsonSkip" | "Syntax.jsonDefault", [site]) => {
                self.field_site(site)?;
                return Ok(if op == "Syntax.jsonSkip" {
                    Value::Bool(false)
                } else {
                    Value::tag("None", vec![])
                });
            }
            ("Syntax.fieldName" | "Syntax.jsonNames", [site]) => {
                let (data, variant, index) = self.field_site(site)?;
                let name = data.field_name(variant, index);
                self.generated.spelling(name.len(), self.at)?;
                let key = Value::Text(name.into());
                if op == "Syntax.jsonNames" {
                    self.generated.reserve(2, self.at)?;
                    return Ok(Value::tag("Cons", vec![key, Value::tag("Nil", vec![])]));
                }
                return Ok(key);
            }
            ("Syntax.atField", [site, Value::Syntax(expr)]) => {
                let at = self.position(site)?;
                self.generated.tree(expr, self.at)?;
                let mut x = expr.as_ref().clone();
                x.at = at;
                if let Node::Call(f, _) = &mut x.node {
                    f.at = at;
                }
                return Ok(Value::Syntax(Arc::new(x)));
            }
            ("Syntax.failField", [site, Value::Text(message)]) => {
                return Err(Error::new("E501", self.position(site)?, message.as_ref()));
            }
            _ => return Err(Error::new("E502", self.at, "invalid syntax constructor")),
        };
        if let Node::Lit(s) = &node {
            self.generated.spelling(s.len(), self.at)?;
        }
        let mut expr = Expr::new(self.at, node);
        expr.expansion = self.origin.clone();
        self.generated.reserve(1, self.at)?;
        Ok(Value::Syntax(Arc::new(expr)))
    }
    fn position(&self, site: &Value) -> Result<usize> {
        let (data, variant, index) = self.field_site(site)?;
        Ok(data.field_positions[variant][index])
    }
    fn field_site(&self, site: &Value) -> Result<(&Data, usize, usize)> {
        let (constructor, index) = pair(site, self.at)?;
        let invalid = || Error::new("E501", self.at, "expected a reflected field position");
        let (Value::Syntax(ctor), Value::Int(i, _)) = (constructor, index) else {
            return Err(invalid());
        };
        let Node::Var(path) = &ctor.node else {
            return Err(invalid());
        };
        let key = path.trim_start_matches("::");
        let Some(Origin::Constructor(owner)) = self.declarations.names.get(key).map(|s| &s.origin)
        else {
            return Err(invalid());
        };
        let data = &self.declarations.data[owner];
        data.require_representation(self.caller, self.at)?;
        let tag = key.rsplit('.').next().unwrap();
        let variant = data
            .variants
            .iter()
            .position(|(n, _)| n == tag)
            .ok_or_else(invalid)?;
        let index = *i as usize;
        data.field_positions[variant]
            .get(index)
            .ok_or_else(invalid)?;
        Ok((data, variant, index))
    }
    fn expressions(&mut self, values: &Value) -> Result<Vec<Expr>> {
        items(values, self.at)?
            .into_iter()
            .map(|v| match v {
                Value::Syntax(x) => {
                    self.generated.tree(x, self.at)?;
                    Ok(x.as_ref().clone())
                }
                _ => Err(Error::new("E502", self.at, "expected expression syntax")),
            })
            .collect()
    }
    fn cases(&mut self, arms: &Value) -> Result<Vec<Arm>> {
        let mut output = Vec::new();
        let mut arity = None;
        for arm in items(arms, self.at)? {
            let (args, body) = pair(arm, self.at)?;
            let Value::Syntax(body) = body else {
                return Err(Error::new("E502", self.at, "expected an expression body"));
            };
            let args = self
                .expressions(args)?
                .into_iter()
                .map(pattern)
                .collect::<Result<Vec<_>>>()?;
            if args.is_empty() || *arity.get_or_insert(args.len()) != args.len() {
                return Err(Error::new(
                    "E101",
                    self.at,
                    "invalid generated pattern arity",
                ));
            }
            self.generated.tree(body, self.at)?;
            output.push(Arm {
                args,
                body: body.as_ref().clone(),
                guard: None,
            });
        }
        if output.is_empty() {
            return Err(Error::new("E102", self.at, "empty generated match"));
        }
        Ok(output)
    }
}

pub(super) fn pattern(x: Expr) -> Result<Pat> {
    match x.node {
        Node::Lit(s) => Ok(Pat::Lit(s)),
        Node::Var(n) if n.starts_with("::") => Ok(Pat::Tag(n, vec![])),
        Node::Var(n) => Ok(Pat::Bind(n)),
        Node::Tuple(xs) => Ok(Pat::Tuple(
            xs.into_iter().map(pattern).collect::<Result<_>>()?,
        )),
        Node::Call(f, xs) if matches!(f.node, Node::Var(_)) => {
            let Node::Var(n) = f.node else { unreachable!() };
            Ok(Pat::Tag(
                n,
                xs.into_iter().map(pattern).collect::<Result<_>>()?,
            ))
        }
        _ => Err(Error::new("E101", x.at, "invalid generated pattern")),
    }
}
