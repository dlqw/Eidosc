//! Convert a checked macro's result into ordinary declarations. The owning
//! module and target type always come from the annotated declaration.
use super::*;
use crate::{eval::Value, kind::Kind};
use std::collections::BTreeSet;

fn invalid(at: usize) -> Error {
    Error::new("E501", at, "invalid generated declaration")
}

pub(super) fn items(mut xs: &Value, at: usize) -> Result<Vec<&Value>> {
    let mut values = Vec::new();
    while let Value::Tag(name, fields) = xs {
        match (name.as_str(), &fields[..]) {
            ("Nil", []) => return Ok(values),
            ("Cons", [head, tail]) => {
                values.push(head);
                xs = tail;
            }
            _ => break,
        }
    }
    Err(invalid(at))
}

pub(super) fn text(v: &Value, at: usize) -> Result<&str> {
    match v {
        Value::Text(s) => Ok(s),
        _ => Err(invalid(at)),
    }
}
pub(super) fn pair(v: &Value, at: usize) -> Result<(&Value, &Value)> {
    if let Value::Product(xs) = v
        && let [a, b] = xs.as_slice()
    {
        Ok((a, b))
    } else {
        Err(invalid(at))
    }
}

pub(super) fn field(v: &Value, at: usize) -> Result<Ty> {
    let Value::Tag(tag, xs) = v else {
        return Err(invalid(at));
    };
    match (
        tag.strip_prefix("#reflection.")
            .ok_or_else(|| invalid(at))?,
        &xs[..],
    ) {
        ("NamedType", [name]) => Ok(Ty::name(text(name, at)?)),
        ("AppliedType", [f, x]) => Ok(field(f, at)?.app(field(x, at)?)),
        ("TupleType", [parts]) => Ok(Ty::Tuple(
            items(parts, at)?
                .into_iter()
                .map(|p| field(p, at))
                .collect::<Result<_>>()?,
        )),
        ("FunctionType", [x, e, y]) => Ok(field(x, at)?.arrow(field(e, at)?, field(y, at)?)),
        ("QuantifiedType", [vars, t]) => Ok(Ty::Forall(
            items(vars, at)?
                .into_iter()
                .map(|x| text(x, at).map(str::to_owned))
                .collect::<Result<_>>()?,
            Box::new(field(t, at)?),
        )),
        _ => Err(invalid(at)),
    }
}

pub(super) enum Generated {
    Methods(Instance),
    Functions(Vec<Function>),
}

fn projections(d: &Data, xs: &Value, generated: &mut Budget, update: bool) -> Result<Generated> {
    let at = d.head.at;
    let [(_, types)] = d.variants.as_slice() else {
        return Err(Error::new(
            "E501",
            at,
            if update {
                "updates require a single constructor"
            } else {
                "accessors require a single constructor"
            },
        ));
    };
    let target = Ty::applied(&d.head.path(), d.params.iter().map(Ty::name));
    let mut functions = vec![];
    for entry in items(xs, at)? {
        let (Value::Int(index, _), Value::Syntax(body)) = pair(entry, at)? else {
            return Err(invalid(at));
        };
        let i = *index as usize;
        let ty = types.get(i).ok_or_else(|| invalid(at))?;
        let at = d.field_positions[0][i];
        let Node::Lambda(arms) = &body.node else {
            return Err(invalid(at));
        };
        generated.tree(body, at)?;
        let mut label = d.field_name(0, i);
        let result = if update {
            // Identifiers are ASCII. Anonymous fields have a fieldN label.
            label[..1].make_ascii_uppercase();
            label.insert_str(0, "with");
            ty.clone().arrow(Ty::pure(), target.clone())
        } else {
            ty.clone()
        };
        functions.push(Function {
            head: Header {
                at,
                name: format!("{}.{label}", d.head.name),
                module: d.head.module.clone(),
                public: d.head.public && !d.opaque,
                ..Header::default()
            },
            sig: Some(target.clone().arrow(Ty::pure(), result)),
            requires: vec![],
            body: Body::Arms(arms.clone()),
        });
    }
    Ok(Generated::Functions(functions))
}

pub(super) fn decode(
    w: &World,
    d: &Data,
    output: &Value,
    generated: &mut Budget,
) -> Result<Generated> {
    let at = d.head.at;
    let Value::Tag(tag, fields) = output else {
        return Err(invalid(at));
    };
    if matches!(
        tag.as_str(),
        "#reflection.Projections" | "#reflection.Replacements"
    ) && let [entries] = &fields[..]
    {
        return projections(d, entries, generated, tag == "#reflection.Replacements");
    }
    let [class, bounds, methods] = &fields[..] else {
        return Err(invalid(at));
    };
    if tag != "#reflection.Implementation" {
        return Err(invalid(at));
    }
    let name = text(class, at)?;
    let local = w.protocol_name(name, &d.head.module, false, at)?;
    let proto = w
        .protocols
        .get(&local)
        .ok_or_else(|| Error::new("E301", at, format!("unknown protocol {name}")))?;
    let mut params = d.params.as_slice();
    let mut k = &proto.kind;
    while let Kind::Arrow(_, next) = k {
        params = params
            .split_last()
            .ok_or_else(|| Error::new("E501", at, format!("{name} requires a type constructor")))?
            .1;
        k = next;
    }
    let mut requires = BTreeSet::new();
    for bound in items(bounds, at)? {
        let (name, t) = pair(bound, at)?;
        requires.insert((text(name, at)?.into(), field(t, at)?));
    }
    let methods = items(methods, at)?
        .into_iter()
        .map(|m| {
            let (method, body) = pair(m, at)?;
            let Value::Syntax(expr) = body else {
                return Err(invalid(at));
            };
            let Node::Lambda(arms) = &expr.node else {
                return Err(Error::new(
                    "E501",
                    at,
                    "generated methods must be functions",
                ));
            };
            generated.tree(expr, at)?;
            Ok(Function {
                head: Header {
                    at,
                    name: text(method, at)?.into(),
                    module: d.head.module.clone(),
                    ..Header::default()
                },
                sig: None,
                requires: vec![],
                body: Body::Arms(arms.clone()),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Generated::Methods(Instance {
        module: d.head.module.clone(),
        at,
        class: proto.head.path(),
        target: Ty::applied(&d.head.path(), params.iter().map(Ty::name)),
        requires: requires.into_iter().collect(),
        methods,
    }))
}
