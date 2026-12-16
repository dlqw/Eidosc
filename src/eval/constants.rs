//! Reify closed data using the same instantiated constructor fields as IR
//! verification. Never project an inactive variant or serialize a host pointer.
use super::*;

pub(super) fn materialize(world: &World, value: &Value, site: &Expr) -> Result<Expr> {
    Materializer {
        world,
        site,
        remaining: CONSTANT_STEPS,
        text: CONSTANT_STEPS,
    }
    .expression(value, &site.ty, 0)
}

struct Materializer<'a> {
    world: &'a World,
    site: &'a Expr,
    remaining: usize,
    text: usize,
}
impl Materializer<'_> {
    fn node(&self, node: Node, ty: Ty) -> Expr {
        Expr {
            node,
            ty,
            at: self.site.at,
            expansion: self.site.expansion.clone(),
        }
    }
    fn expression(&mut self, v: &Value, t: &Ty, depth: usize) -> Result<Expr> {
        let at = self.site.at;
        if self.remaining == 0 || depth >= 256 {
            return Err(Error::new(
                "E503",
                at,
                "constant expansion budget exhausted",
            ));
        }
        self.remaining -= 1;
        crate::recurse(|| self.convert(v, t, depth + 1))
    }
    fn convert(&mut self, v: &Value, t: &Ty, depth: usize) -> Result<Expr> {
        let at = self.site.at;
        let invalid = || {
            Error::new(
                "E504",
                at,
                format!("cannot materialize a constant of type {t}"),
            )
        };
        let node = match v {
            Value::Tag(name, fields) => {
                let types = self.world.constructor_fields(t, name, at)?;
                if fields.len() != types.len() {
                    return Err(invalid());
                }
                let ctor = Node::Var(name.clone());
                if fields.is_empty() {
                    ctor
                } else {
                    let args = fields
                        .iter()
                        .zip(&types)
                        .map(|(x, t)| self.expression(x, t, depth))
                        .collect::<Result<_>>()?;
                    let signature = Ty::fun(types.into_iter(), t.clone());
                    Node::Call(Box::new(self.node(ctor, signature)), args)
                }
            }
            Value::Product(xs) => {
                let Ty::Tuple(ts) = t else {
                    return Err(invalid());
                };
                if xs.len() != ts.len() {
                    return Err(invalid());
                }
                Node::Tuple(
                    xs.iter()
                        .zip(ts)
                        .map(|(x, t)| self.expression(x, t, depth))
                        .collect::<Result<_>>()?,
                )
            }
            Value::Vector(xs) => {
                let (element, width) = t.vector_shape().ok_or_else(invalid)?;
                if width != xs.len() {
                    return Err(invalid());
                }
                Node::Vector(
                    xs.iter()
                        .map(|x| self.expression(x, &element, depth))
                        .collect::<Result<_>>()?,
                )
            }
            Value::Array(xs) => {
                let Ty::App(root, elem) = t else {
                    return Err(invalid());
                };
                if root.root() != "Array" {
                    return Err(invalid());
                }
                Node::Array(
                    xs.iter()
                        .map(|x| self.expression(x, elem, depth))
                        .collect::<Result<_>>()?,
                )
            }
            Value::Text(s) => {
                // Reifying a shared text handle makes a distinct literal
                // at every occurrence. Charge before allocating that copy.
                self.text = self.text.checked_sub(s.len()).ok_or_else(|| {
                    Error::new("E503", at, "constant text expansion budget exhausted")
                })?;
                Node::Lit(crate::parse::encode_text(s))
            }
            Value::Int(_, _)
            | Value::Wide(_, _)
            | Value::Bool(_)
            | Value::Single(_)
            | Value::Real(_) => Node::Lit(v.to_string()),
            _ => return Err(invalid()),
        };
        Ok(self.node(node, t.clone()))
    }
}

// Evaluate every site before rewriting any function. Postorder keeps nested
// requests in lockstep with replacement and prevents partial publication.
pub fn fold(world: &mut World) -> Result<()> {
    let mut sites = Vec::new();
    for f in world.functions.values() {
        if let Body::Arms(arms) = &f.body {
            for arm in arms {
                for e in arm.guard.iter().chain([&arm.body]) {
                    collect(e, &mut sites)
                }
            }
        }
    }
    if sites.is_empty() {
        return Ok(());
    }
    let module = crate::ir::Module::compile(world, &sites)?;
    let results = sites
        .into_iter()
        .enumerate()
        .map(|(index, site)| {
            let mut machine = Machine::new(world, true);
            let value = execute::entry_value(&mut machine, &module, &format!("#constant{index}"))
                .map_err(|e| e.traced(&site.expansion))?;
            materialize(world, &value, site).map_err(|e| e.traced(&site.expansion))
        })
        .collect::<Result<Vec<_>>>()?;
    let mut replacements = results.into_iter();
    for f in world.functions.values_mut() {
        if let Body::Arms(arms) = &mut f.body {
            for arm in arms {
                for e in arm.guard.iter_mut().chain([&mut arm.body]) {
                    replace(e, &mut replacements)?;
                }
            }
        }
    }
    debug_assert!(replacements.next().is_none());
    Ok(())
}

fn collect<'a>(e: &'a Expr, sites: &mut Vec<&'a Expr>) {
    for child in e.children() {
        collect(child, sites)
    }
    if matches!(&e.node,Node::Macro(n,_) if n=="eval") {
        sites.push(e)
    }
}

fn replace(e: &mut Expr, values: &mut impl Iterator<Item = Expr>) -> Result<()> {
    e.visit_mut(&mut |child| replace(child, values))?;
    if matches!(&e.node,Node::Macro(n,_) if n=="eval") {
        *e = values.next().expect("matching constant site traversal");
    }
    Ok(())
}
