//! The Rust comparison backend consumes expressions instead of SSA.
//! Expose immediately supplied prefixes to its direct call emitter.
use super::*;

pub(super) fn simplify(x: &mut Expr, w: &World, id: &mut usize) -> Result<()> {
    x.visit_mut(&mut |child| simplify(child, w, id))?;
    if let Node::Call(f, args) = &mut x.node
        && let Node::Var(n) = &f.node
        && let Some(fun) = w.functions.get(n)
        && let Body::Arms(arms) = &fun.body
        && arms.len() == 1
        && arms[0].guard.is_none()
        && args.len() == arms[0].args.len()
        && eligible(&arms[0].body, n, 0)
        && let Some(inlined) = inline(w, n, &arms[0], f, args, id)?
    {
        *x = inlined;
    }
    Ok(())
}
fn eligible(e: &Expr, caller: &str, depth: usize) -> bool {
    if depth > 8
        || matches!(
            e.node,
            Node::Lambda(_) | Node::Let(..) | Node::Try(_) | Node::Unsafe(_)
        )
    {
        return false;
    }
    if matches!(&e.node,Node::Var(n) if n==caller) {
        return false;
    }
    e.children()
        .into_iter()
        .all(|c| eligible(c, caller, depth + 1))
}
fn inline(
    w: &World,
    n: &str,
    a: &Arm,
    f: &Expr,
    args: &[Expr],
    id: &mut usize,
) -> Result<Option<Expr>> {
    let sym = &w.names[n];
    if sym
        .ty
        .split(sym.arity)
        .0
        .iter()
        .any(|t| matches!(t, Ty::Forall(..)))
    {
        return Ok(None);
    }
    let mut captures = vec![];
    let mut env = Map::new();
    let mut found = false;
    for (p, arg) in a.args.iter().zip(args) {
        let Pat::Bind(param) = p else { return Ok(None) };
        let mut save = |x: &Expr| {
            *id += 1;
            let name = format!("#saved_{id}");
            captures.push((name.clone(), x.clone()));
            Expr {
                ty: x.ty.clone(),
                node: Node::Var(name),
                at: x.at,
                expansion: x.expansion.clone(),
            }
        };
        let value = if let Node::Call(base, xs) = &arg.node
            && let Node::Var(name) = &base.node
            && w.names
                .get(name)
                .is_some_and(|s| s.arity > xs.len() && matches!(s.origin, Origin::Function))
        {
            found = true;
            Expr {
                at: arg.at,
                expansion: arg.expansion.clone(),
                ty: arg.ty.clone(),
                node: Node::Call(base.clone(), xs.iter().map(save).collect()),
            }
        } else {
            save(arg)
        };
        env.insert(param.clone(), value);
    }
    if !found {
        return Ok(None);
    }
    let mut solver = w.solver.isolated();
    solver.unify(&sym.ty, &f.ty, f.at)?;
    let mut body = a.body.clone();
    substitute(&mut body, &env, &solver)?;
    for (name, val) in captures.into_iter().rev() {
        let result = body.ty.clone();
        body = val.bind(Pat::Bind(name), body);
        body.ty = result;
    }
    Ok(Some(body))
}
fn substitute(x: &mut Expr, env: &Map<String, Expr>, solver: &crate::solve::Solver) -> Result<()> {
    if let Node::Var(n) = &x.node
        && let Some(value) = env.get(n)
    {
        *x = value.clone();
        return Ok(());
    }
    x.ty = solver.resolve(&x.ty);
    x.visit_mut(&mut |v| substitute(v, env, solver))?;
    if let Node::Call(f, args) = &mut x.node
        && let Node::Call(g, prefix) = &mut f.node
    {
        prefix.append(args);
        *args = std::mem::take(prefix);
        *f = g.clone();
    }
    Ok(())
}
