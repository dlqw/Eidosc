//! Reflection exposes qualified, kind-checked declarations, before methods
//! are generated. Re-use the same visibility gate as constructor patterns.
use super::*;
use crate::solve::Subst;
use crate::{eval::Value, kind::Kind};
use std::sync::Arc;

fn list(xs: impl DoubleEndedIterator<Item = Value>) -> Value {
    xs.rfold(Value::tag("Nil", vec![]), |tail, head| {
        Value::tag("Cons", vec![head, tail])
    })
}

fn parameter(k: &Kind) -> Value {
    match k {
        Kind::Type => Value::tag("#reflection.ValueKind", vec![]),
        Kind::Row => Value::tag("#reflection.RowKind", vec![]),
        Kind::Nat => Value::tag("#reflection.NaturalKind", vec![]),
        Kind::Arrow(a, b) => Value::tag("#reflection.ArrowKind", vec![parameter(a), parameter(b)]),
        Kind::Var(_) => unreachable!("declaration kinds have been resolved"),
    }
}

pub(super) fn field(ty: &Ty) -> Value {
    match ty {
        Ty::Name(n) => Value::tag(
            "#reflection.NamedType",
            vec![Value::Text(n.as_str().into())],
        ),
        Ty::App(f, x) => Value::tag("#reflection.AppliedType", vec![field(f), field(x)]),
        Ty::Tuple(xs) => Value::tag("#reflection.TupleType", vec![list(xs.iter().map(field))]),
        Ty::Fn(x, e, y) => Value::tag(
            "#reflection.FunctionType",
            vec![field(x), field(e), field(y)],
        ),
        Ty::Forall(ns, t) => Value::tag(
            "#reflection.QuantifiedType",
            vec![
                list(ns.iter().map(|s| Value::Text(s.as_str().into()))),
                field(t),
            ],
        ),
        Ty::Var(_) | Ty::Hole => {
            unreachable!("declaration fields are closed over named parameters")
        }
    }
}

pub(super) fn inspect(
    w: &World,
    caller: &str,
    x: &Expr,
    origin: &OriginTrace,
    generated: &mut Budget,
) -> Result<Value> {
    let Node::Var(path) = &x.node else {
        return Err(Error::new("E502", x.at, "reflection expects a type name"));
    };
    let name = path.trim_start_matches("::");
    let module = x.expansion.as_ref().map_or(caller, |site| &site.module);
    let local = crate::world::resolve_path(module, path, |k| w.data.contains_key(k));
    w.packages.require(module, &local, x.at)?;
    let data = w
        .data
        .get(&local)
        .ok_or_else(|| Error::new("E502", x.at, format!("unknown data type {name}")))?;
    data.require_representation(caller, x.at)?;
    let mut kind = &w.kinds[&data.head.path()];
    let mut params = Vec::new();
    for p in &data.params {
        let Kind::Arrow(input, rest) = kind else {
            unreachable!("constructor arity checked")
        };
        params.push(Value::Product(vec![
            Value::Text(p.as_str().into()),
            parameter(input),
        ]));
        kind = rest;
    }
    let variants = variants(data, &Subst::new(), x.at, origin, generated)?;
    Ok(Value::tag(
        "#reflection.Declaration",
        vec![
            Value::Text(data.head.path().into()),
            list(params.into_iter()),
            variants,
        ],
    ))
}

pub(super) fn applied(
    w: &World,
    caller: &str,
    t: &Ty,
    at: usize,
    origin: &OriginTrace,
    generated: &mut Budget,
) -> Result<Value> {
    let data = w
        .data
        .get(t.root())
        .ok_or_else(|| Error::new("E501", at, format!("no visible structure for {t}")))?;
    data.require_representation(caller, at)?;
    let (_, args) = t.parts();
    if args.len() != data.params.len() {
        return Err(Error::new(
            "E501",
            at,
            format!("expected fully applied {t}"),
        ));
    }
    let subst = data
        .params
        .iter()
        .map(Ty::name)
        .zip(args.into_iter().cloned())
        .collect();
    variants(data, &subst, at, origin, generated)
}
fn variants(
    data: &Data,
    subst: &Subst,
    at: usize,
    origin: &OriginTrace,
    generated: &mut Budget,
) -> Result<Value> {
    generated.reserve(data.variants.len(), at)?;
    let variants = list(data.variants.iter().map(|(tag, fields)| {
        let name = format!("{}{tag}", data.head.module);
        let mut handle = Expr::var(at, format!("::{name}"));
        handle.expansion = origin.clone();
        Value::tag(
            "#reflection.Constructor",
            vec![
                Value::Text(name.into()),
                Value::Syntax(Arc::new(handle)),
                list(fields.iter().map(|ty| field(&ty.substitute(subst)))),
            ],
        )
    }));
    Ok(variants)
}
