//! Performance contracts are checked on all control-flow paths. A callee
//! reached with different type arguments may select a different instance.
use super::*;

pub(super) fn check(w: &World, m: &mut Module) -> Result<()> {
    let mut tail_roots = vec![];
    for (name, f) in &w.functions {
        if f.head.has("noalloc") {
            noalloc(w, m, name)?;
        }
        if f.head.has("tailrec") {
            tail_roots.push(name.as_str());
        }
    }
    if !tail_roots.is_empty() {
        tail_groups(w, m, &tail_roots)?;
    }
    Ok(())
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Instance {
    name: String,
    signature: Ty,
    captures: Vec<Ty>,
}

impl Instance {
    fn function(name: String, signature: Ty) -> Self {
        Self {
            name,
            signature,
            captures: vec![],
        }
    }
    fn bindings(&self, w: &World, body: &FunctionIr) -> Result<crate::solve::Solver> {
        let mut solver = w.solver.isolated();
        solver.unify(&body.signature, &self.signature, body.at)?;
        for (&r, ty) in body.blocks[0].params.iter().zip(&self.captures) {
            solver.unify(&body.types[r], ty, body.at)?;
        }
        Ok(solver)
    }
}

fn direct_folds(
    w: &World,
    m: &Module,
    body: &FunctionIr,
    solver: &crate::solve::Solver,
) -> Map<Reg, Option<Instance>> {
    let mut proven = Map::new();
    for plan in body.loop_callbacks(w, m) {
        let def = plan.definition;
        if !plan.consumers.iter().all(
            |i| matches!(&i.op, Op::Direct(c) if matches!(c.name.as_str(),"fold"|"#fold.range")),
        ) {
            continue;
        }
        let resolve = |r| solver.resolve(&body.types[r]);
        // A quantified adapter may require separate environments for
        // different instantiations. The direct path does not use these slots.
        let captures = def
            .args
            .iter()
            .map(|v| resolve(v.reg()))
            .collect::<Vec<_>>();
        if captures
            .iter()
            .any(|t| matches!(t, Ty::Forall(..) | Ty::Fn(..)))
        {
            continue;
        }
        let callback = match &def.op {
            Op::Closure(n) => Instance {
                name: n.clone(),
                signature: resolve(def.dst),
                captures,
            },
            Op::Partial(c) => {
                Instance::function(plan.symbol.to_owned(), solver.resolve(&c.signature))
            }
            _ => unreachable!(),
        };
        proven.insert(def.dst, None);
        for call in plan.consumers {
            proven.insert(call.dst, Some(callback.clone()));
        }
    }
    proven
}

fn noalloc(w: &World, m: &Module, name: &str) -> Result<()> {
    let root = Instance::function(name.to_owned(), w.names[name].ty.clone());
    let mut parents = Map::from([(root.clone(), None)]);
    let mut queue = std::collections::VecDeque::from([root]);
    while let Some(key) = queue.pop_front() {
        let wrapper;
        let body = if let Some(body) = m.bodies.get(&key.name) {
            body
        } else if w
            .names
            .get(&key.name)
            .is_some_and(|s| matches!(s.origin, Origin::Builtin | Origin::Constructor(_)))
        {
            wrapper = m.intrinsic(w, &key.name, &key.signature, w.functions[name].head.at)?;
            &wrapper
        } else {
            return Err(Error::new(
                "E601",
                w.functions[name].head.at,
                "cannot verify external allocation behavior",
            ));
        };
        let solver = key.bindings(w, body)?;
        let mut folds = direct_folds(w, m, body, &solver);
        for i in body.blocks.iter().flat_map(|block| &block.code) {
            match folds.remove(&i.dst).map_or_else(
                || allocation(w, m, body, &solver, i, &w.names[name].bounds),
                Ok,
            ) {
                Ok(None) => {}
                Ok(Some(child)) => {
                    if parents.contains_key(&child) {
                        continue;
                    }
                    if !child.signature.within_resolution_budget()
                        || !child.captures.iter().all(Ty::within_resolution_budget)
                    {
                        return Err(Error::new(
                            "E601",
                            i.at,
                            format!(
                                "type expansion limit exceeded while proving {} allocation-free",
                                child.name
                            ),
                        ));
                    }
                    parents.insert(child.clone(), Some(key.clone()));
                    queue.push_back(child);
                }
                Err(reason) => {
                    let mut path = vec![key.name.as_str()];
                    let mut cursor = &key;
                    while let Some(parent) = &parents[cursor] {
                        path.push(&parent.name);
                        cursor = parent;
                    }
                    path.reverse();
                    return Err(Error::new(
                        "E601",
                        i.at,
                        format!(
                            "allocation cannot be excluded in {}: {reason}",
                            path.join(" -> ")
                        ),
                    ));
                }
            }
        }
    }
    Ok(())
}

fn allocation(
    w: &World,
    m: &Module,
    body: &FunctionIr,
    solver: &crate::solve::Solver,
    i: &Instruction,
    bounds: &[Bound],
) -> std::result::Result<Option<Instance>, String> {
    match &i.op {
        Op::Invoke(n) => {
            let child = &m.bodies[n];
            return Ok(Some(Instance {
                name: n.clone(),
                signature: solver.resolve(&child.signature),
                captures: i.args[..i.args.len() - child.arity]
                    .iter()
                    .map(|v| solver.resolve(&body.types[v.reg()]))
                    .collect(),
            }));
        }
        Op::Direct(c) => {
            let signature = solver.resolve(&c.signature);
            let key = c.specialized_target(w, &signature).ok_or_else(|| {
                if matches!(c.evidence, Evidence::Dynamic(_)) {
                    format!("dynamic dispatch of {}", c.name)
                } else {
                    format!("unresolved method {}", c.name)
                }
            })?;
            let Some(sym) = w.names.get(&key) else {
                return Err(key);
            };
            if sym.arity != i.args.len() {
                return Err(format!("partial application of {key}"));
            }
            match sym.origin {
                Origin::Function => return Ok(Some(Instance::function(key, signature))),
                Origin::Foreign if w.functions[&key].head.address_declaration() => {}
                Origin::Builtin
                    if crate::hardware::is_operation(&key)
                        || crate::numeric::Numeric::lookup(&key).is_some()
                        || crate::numeric::Scalar::lookup(&key)
                            .is_some_and(|op| !op.allocates()) => {}
                Origin::Builtin
                    if matches!(
                        key.as_str(),
                        "splat"
                            | "load"
                            | "get"
                            | "Array.get"
                            | "select"
                            | "len"
                            | "Array.size"
                            | "parseInt"
                            | "Text.bytes"
                            | "Text.fromBytes"
                            | "Text.byteLength"
                            | "Text.scalarCount"
                            | "Text.startsWith"
                            | "Text.endsWith"
                            | "Text.contains"
                    ) => {}
                _ => return Err(key),
            }
        }
        Op::Construct { .. }
            if !i.args.is_empty() && w.data[body.types[i.dst].root()].recursive =>
        {
            return Err("recursive constructor may allocate on shared input".into());
        }
        Op::Quantify => {
            let from = solver.resolve(&body.types[i.args[0].reg()]);
            let mut probe = solver.isolated();
            let to = probe.instantiate(&from, &[], &Set::new()).0;
            if crate::representation::InstanceShape::analyze(&w.layouts(), &from, &to, i.at)
                .map_err(|err| err.message)?
                .allocates
            {
                return Err("quantified container storage".into());
            }
        }
        Op::Instantiate => {
            let from = solver.resolve(&body.types[i.args[0].reg()]);
            let to = solver.resolve(&body.types[i.dst]);
            let shape =
                crate::representation::InstanceShape::analyze(&w.layouts(), &from, &to, i.at)
                    .map_err(|err| err.message)?;
            if shape.allocates {
                return Err("specialized container storage".into());
            }
        }
        Op::Binary(op) if matches!(op.as_str(), "==" | "!=") => {
            let ty = solver.resolve(&body.types[i.args[0].reg()]);
            if w.equality_scratch(&ty, bounds, i.at)
                .map_err(|e| e.message)?
            {
                return Err(format!(
                    "structural comparison of {ty} may allocate temporary storage"
                ));
            }
        }
        Op::Array => return Err("array storage".into()),
        // Both operations lower to immortal UTF-8 constants, including
        // names resolved while specializing generic functions.
        Op::Literal(_) | Op::TypeName => {}
        Op::Pack(_)
            if solver.resolve(&body.types[i.dst])
                != solver.resolve(&body.types[i.args[0].reg()]) =>
        {
            return Err("dynamic protocol receiver".into());
        }
        Op::Apply => return Err("indirect call".into()),
        Op::Partial(_) | Op::Closure(_) if !i.args.is_empty() => {
            return Err("captured environment".into());
        }
        _ => {}
    }
    Ok(None)
}

fn static_target(i: &Instruction) -> Option<&str> {
    match &i.op {
        Op::Closure(n) | Op::Invoke(n) => Some(n),
        Op::Partial(c) | Op::Direct(c) => c.static_target(),
        _ => None,
    }
}

fn tail_groups(w: &World, m: &mut Module, roots: &[&str]) -> Result<()> {
    let roots = roots.iter().copied().collect::<Set<_>>();
    let edges = m
        .bodies
        .iter()
        .map(|(name, body)| {
            let calls = body
                .blocks
                .iter()
                .flat_map(|b| &b.code)
                .filter_map(static_target)
                .collect();
            (name.as_str(), calls)
        })
        .collect();
    let mut obligations = Map::new();
    for group in crate::components::cycles(&edges) {
        if !group.is_disjoint(&roots) {
            for &name in &group {
                obligations.insert(name.to_owned(), verify_tail_edges(w, m, name, &group)?);
            }
        }
    }
    for (name, required) in obligations {
        m.bodies.get_mut(&name).unwrap().required_tails = required;
    }
    Ok(())
}
fn verify_tail_edges(w: &World, m: &Module, name: &str, group: &Set<&str>) -> Result<Set<Reg>> {
    let mut required = Set::new();
    let body = &m.bodies[name];
    let adapters = if body.blocks[0]
        .params
        .iter()
        .any(|&r| matches!(body.types[r], Ty::Forall(..)))
    {
        Adapters::infer(
            &w.layouts(),
            m,
            body,
            &w.solver.isolated(),
            None,
            &Map::new(),
            &Indirect::default(),
        )?
    } else {
        Adapters::default()
    };
    for block in &body.blocks {
        for i in &block.code {
            let Some(target) = static_target(i).filter(|key| group.contains(key)) else {
                continue;
            };
            required.insert(i.dst);
            let tail = matches!(block.end,End::Return(Operand::Take(r)) if r==i.dst)
                && block.code.last().is_some_and(|x| x.dst == i.dst);
            if !tail
                || !matches!(&i.op,Op::Direct(c) if body.tail_compatible(w,&body.signature,&c.signature,i,&adapters))
            {
                return Err(Error::new(
                    "E603",
                    i.at,
                    format!("cannot guarantee constant stack for {name} -> {target}"),
                ));
            }
        }
    }
    Ok(required)
}

impl FunctionIr {
    pub(crate) fn tail_compatible(
        &self,
        w: &World,
        caller: &Ty,
        signature: &Ty,
        call: &Instruction,
        adapters: &Adapters,
    ) -> bool {
        use crate::representation::Layout;
        let arity = call.args.len();
        if self.blocks[0].params.len() != arity || self.arity != arity {
            return false;
        }
        let (from, result) = caller.split(arity);
        let (to, output) = signature.split(arity);
        from.len() == arity
            && to.len() == arity
            && result == output
            && from.iter().zip(&to).enumerate().all(|(index, (a, b))| {
                let formal = self.blocks[0].params[index];
                match (
                    adapters.slots.get(&formal),
                    adapters
                        .inputs
                        .get(&(call.dst, index, None))
                        .or_else(|| adapters.slots.get(&call.args[index].reg())),
                ) {
                    (Some(have), Some(need)) => {
                        // A monomorphic adapter is always an entry/environment pair.
                        // For open types specialization could collapse distinct uses,
                        // so equal cardinality alone cannot prove the contract.
                        have == need
                            || have.len() == need.len()
                                && have.iter().chain(need).all(|t| t.vars().is_empty())
                    }
                    (None, None) => Layout::compatible(w, a, b, self.at),
                    _ => false,
                }
            })
    }
}
