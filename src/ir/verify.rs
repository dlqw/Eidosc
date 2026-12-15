//! Forward proof of the transfer plan, independent of backwards liveness.
mod coverage;
mod effects;
use super::*;
use crate::solve::Solver;

#[derive(Clone, Default)]
struct State {
    owned: Set<Reg>,
    tags: Map<Reg, String>,
    // Projection still requires its tag proof after a call, but a pending
    // storage candidate may not keep the cell alive across that call.
    reusable: Set<Reg>,
}
impl State {
    fn use_value(&mut self, x: Operand, at: usize) -> Result<()> {
        let r = x.reg();
        if !self.owned.contains(&r) {
            return Err(invalid(at, format!("use of unavailable register %{r}")));
        }
        if matches!(x, Operand::Take(_)) {
            self.owned.remove(&r);
            self.tags.remove(&r);
            self.reusable.remove(&r);
        }
        Ok(())
    }
    fn release(&mut self, regs: &[Reg], at: usize) -> Result<()> {
        for &r in regs {
            self.use_value(Operand::Take(r), at)?
        }
        Ok(())
    }
    fn finish(&self, at: usize) -> Result<()> {
        if self.owned.is_empty() {
            Ok(())
        } else {
            Err(invalid(
                at,
                format!("live values on exit: {:?}", self.owned),
            ))
        }
    }
    fn send(mut self, e: &Edge, f: &FunctionIr, incoming: &mut [Option<State>]) -> Result<()> {
        let params = &f.blocks[e.target].params;
        if params.len() != e.args.len() {
            return Err(invalid(f.at, "block argument count mismatch"));
        }
        self.release(&e.drops, f.at)?;
        for (&v, &p) in e.args.iter().zip(params) {
            self.use_value(v, f.at)?;
            expect(&f.types[p], &f.types[v.reg()], f.at)?;
        }
        match &mut incoming[e.target] {
            None => incoming[e.target] = Some(self),
            Some(other) => {
                if other.owned != self.owned {
                    return Err(invalid(f.at, "inconsistent ownership at join"));
                }
                other.tags.retain(|k, v| self.tags.get(k) == Some(v));
                other.reusable.clear();
            }
        }
        Ok(())
    }
}
fn expect(t: &Ty, actual: &Ty, at: usize) -> Result<()> {
    if t.alpha_equivalent(actual) {
        Ok(())
    } else {
        Err(invalid(at, format!("expected {t}, found {actual}")))
    }
}
fn coerce(t: &Ty, actual: &Ty, at: usize) -> Result<()> {
    if crate::effects::compatible(t, actual) {
        Ok(())
    } else {
        Err(invalid(at, format!("expected {t}, found {actual}")))
    }
}
fn check_args(w: &World, expected: &[Ty], actual: &[Ty], at: usize) -> Result<()> {
    if expected.len() != actual.len() {
        return Err(invalid(at, "argument count mismatch"));
    }
    for (t, a) in expected.iter().zip(actual) {
        if matches!(t, Ty::Forall(..) | Ty::Fn(..)) {
            w.solver.isolated().accept(t, a, at)?
        } else {
            expect(t, a, at)?
        }
    }
    Ok(())
}

pub(super) fn evidence_arity(
    w: &World,
    c: &Callee,
    specialization: Option<&Solver>,
) -> Option<usize> {
    let symbol = w.names.get(&c.name)?;
    if !matches!(symbol.origin, Origin::Method) {
        return matches!(c.evidence, Evidence::Ordinary).then_some(symbol.arity);
    }
    let (class, _) = symbol.bounds.first()?;
    let Ty::Fn(_, effect, result) = &c.signature else {
        return None;
    };
    match &c.evidence {
        Evidence::Dynamic(cls) if cls == class && c.signature.dynamic_receiver(class) => {
            let proto = w.dynamic(cls, 0).ok()?;
            let method = c.name.strip_prefix(&proto.head.module)?;
            let Ty::Fn(_, declared_fx, declared_result) = &proto.methods.get(method)?.signature
            else {
                return None;
            };
            (effect == declared_fx && result == declared_result).then_some(1)
        }
        Evidence::Parameter(cls)
            if cls == class
                && !c.signature.dynamic_receiver(class)
                && w.method(&c.name, &c.signature).is_none() =>
        {
            Some(1)
        }
        Evidence::Static(key) => {
            let resolved = specialization.map(|solver| solver.resolve(&c.signature));
            let signature = resolved.as_ref().unwrap_or(&c.signature);
            if signature.dynamic_receiver(class)
                || w.method(&c.name, signature).as_ref() != Some(key)
            {
                return None;
            }
            if key == "#map_array" {
                Some(symbol.arity)
            } else {
                Some(w.names.get(key)?.arity)
            }
        }
        _ => None,
    }
}

fn literal(s: &str, ty: &Ty, at: usize) -> Result<()> {
    let valid = match ty {
        Ty::Name(n) if n == "Text" => crate::parse::valid_text_literal(s),
        Ty::Name(n) if n == "bool" => matches!(s, "true" | "false"),
        Ty::Name(n)
            if matches!(n.as_str(), "f32" | "f64") && matches!(s, "NaN" | "inf" | "-inf") =>
        {
            true
        }
        _ => crate::numeric::valid_literal(s, ty),
    };
    if valid {
        Ok(())
    } else {
        Err(invalid(at, format!("invalid literal {s} for {ty}")))
    }
}

fn operation(
    w: &World,
    m: &Module,
    f: &FunctionIr,
    i: &Instruction,
    state: &State,
    specialization: Option<&Solver>,
) -> Result<()> {
    let at = i.at;
    let ty = &f.types[i.dst];
    let args = i
        .args
        .iter()
        .map(|x| f.types[x.reg()].clone())
        .collect::<Vec<_>>();
    let err = || invalid(at, format!("invalid {:?} with {args:?} -> {ty}", i.op));
    match (&i.op, args.as_slice()) {
        (Op::Literal(s), []) => literal(s, ty, at),
        (Op::Tuple, _) => match ty {
            Ty::Tuple(fields) => check_args(w, fields, &args, at),
            _ => Err(err()),
        },
        (Op::Vector, _) => {
            let (element, width) = ty.vector_shape().ok_or_else(err)?;
            if args.len() != width {
                return Err(err());
            }
            args.iter().try_for_each(|a| expect(&element, a, at))
        }
        (Op::Array, _) if ty.root() == "Array" && ty.parts().1.len() == 1 => {
            args.iter().try_for_each(|a| expect(ty.parts().1[0], a, at))
        }
        (Op::Binary(op), [a, b]) => {
            expect(a, b, at)?;
            if matches!(op.as_str(), "==" | "!=" | "<" | "<=" | ">" | ">=") {
                let out = if a.root() == "Simd" {
                    Ty::name("Mask").app((*a.parts().1.get(1).ok_or_else(err)?).clone())
                } else {
                    let class = if matches!(op.as_str(), "==" | "!=") {
                        comparison::EQUALITY
                    } else {
                        comparison::ORDER
                    };
                    let operand = specialization.map_or_else(|| a.clone(), |s| s.resolve(a));
                    w.comparison(class, &operand, at)
                        .map_err(|e| invalid(at, e.message))?;
                    Ty::name("bool")
                };
                expect(&out, ty, at)
            } else {
                if !matches!(op.as_str(), "+" | "-" | "*" | "/" | "%") {
                    return Err(err());
                }
                w.dictionary_requirements("Num", a, at)
                    .map_err(|e| invalid(at, e.message))?;
                expect(a, ty, at)
            }
        }
        (Op::Project(tag, index), [t]) => {
            if let Some(name) = tag
                && state.tags.get(&i.args[0].reg()) != Some(name)
            {
                return Err(invalid(at, "field access without a dominating tag check"));
            }
            let types = fields(w, t, tag.as_deref(), at)?;
            expect(types.get(*index).ok_or_else(err)?, ty, at)
        }
        (Op::Construct { tag, reuse }, _) => {
            if let Some(r) = reuse {
                if !matches!(r, Operand::Take(_)) || !state.reusable.contains(&r.reg()) {
                    return Err(invalid(at, "storage reuse without a live decomposition"));
                }
                if args.is_empty() || !w.data.get(ty.root()).is_some_and(|d| d.recursive) {
                    return Err(invalid(at, "reuse requires a heap-allocated constructor"));
                }
                expect(ty, &f.types[r.reg()], at)?
            }
            check_args(w, &fields(w, ty, Some(tag), at)?, &args, at)
        }
        (Op::Invoke(key), _) => {
            let child = m.bodies.get(key).ok_or_else(err)?;
            let params = child.blocks[0]
                .params
                .iter()
                .map(|&r| child.types[r].clone())
                .collect::<Vec<_>>();
            check_args(w, &params, &args, at)?;
            expect(&child.result, ty, at)
        }
        (Op::Closure(key), _) => {
            let body = m.bodies.get(key).ok_or_else(err)?;
            expect(&body.signature, ty, at)?;
            let p = &body.blocks[0].params;
            let captures = p[..p.len() - body.arity]
                .iter()
                .map(|&j| body.types[j].clone())
                .collect::<Vec<_>>();
            check_args(w, &captures, &args, at)
        }
        (Op::Quantify, [t]) if matches!(ty, Ty::Forall(..)) => {
            w.solver.isolated().check_argument(ty, t, Set::new(), at)
        }
        (Op::Widen, [t]) if matches!(ty, Ty::Fn(..)) => coerce(ty, t, at),
        (Op::Instantiate, [t]) => {
            let mut solver = w.solver.isolated();
            let instance = match t {
                Ty::Forall(_, body) => solver.named(body, &mut Map::new()),
                _ => solver.instantiate(t, &[], &Set::new()).0,
            };
            // A declared scheme can permit more effects than its implementation.
            solver.accept(ty, &instance, at)
        }
        (Op::Direct(c) | Op::Partial(c), _) => {
            let s = w.names.get(&c.name).ok_or_else(err)?;
            let mut solver = w.solver.isolated();
            let additional = if matches!(s.origin, Origin::Method) {
                s.bounds.get(1..).ok_or_else(err)?
            } else {
                &[]
            };
            let (sig, bounds) = solver.instantiate(&s.ty, additional, &Set::new());
            solver.unify(&sig, &c.signature, at)?;
            if !bounds.is_empty() {
                let specialize =
                    |ty: &Ty| specialization.map_or_else(|| ty.clone(), |s| s.resolve(ty));
                if !specialize(&c.signature).dynamic_receiver(&s.bounds[0].0) {
                    for (class, target) in bounds {
                        let target = specialize(&solver.resolve(&target));
                        w.dictionary_requirements(&class, &target, at)
                            .map_err(|e| invalid(at, e.message))?;
                    }
                }
            }
            let arity = evidence_arity(w, c, specialization).ok_or_else(err)?;
            if args.len() > arity || matches!(i.op, Op::Partial(_)) != (args.len() < arity) {
                return Err(err());
            }
            let (inputs, out) = c.signature.split(args.len());
            check_args(w, &inputs, &args, at)?;
            expect(&out, ty, at)
        }
        (Op::Apply, [Ty::Fn(input, _, out), a]) => {
            check_args(
                w,
                std::slice::from_ref(input.as_ref()),
                std::slice::from_ref(a),
                at,
            )?;
            expect(out, ty, at)
        }
        (Op::Pack(table), [receiver]) => table.verify(w, ty, receiver, specialization, at),
        (Op::TypeName, [_]) => expect(&Ty::name("Text"), ty, at),
        _ => Err(err()),
    }
}

pub(super) fn verify(f: &FunctionIr, w: &World, m: &Module) -> Result<()> {
    verify_in(f, w, m, None)
}

pub(super) fn verify_in(
    f: &FunctionIr,
    w: &World,
    m: &Module,
    specialization: Option<&Solver>,
) -> Result<()> {
    let at = f.at;
    if f.blocks.is_empty() {
        return Err(invalid(at, "missing entry block"));
    }
    let permitted = effects::permitted(f)?;
    let mut incoming = vec![None; f.blocks.len()];
    incoming[0] = Some(State::default());
    let mut defined = Set::new();
    for b in &f.blocks {
        for &r in b.params.iter().chain(b.code.iter().map(|i| &i.dst)) {
            if r >= f.types.len() || !defined.insert(r) || f.types[r].contains(&Ty::Hole) {
                return Err(invalid(at, "invalid SSA definition"));
            }
        }
    }
    let entry = &f.blocks[0].params;
    let (params, result) = f.signature.split(f.arity);
    let start = entry
        .len()
        .checked_sub(f.arity)
        .ok_or_else(|| invalid(at, "missing parameters"))?;
    for (&v, t) in entry[start..].iter().zip(params) {
        expect(&t, &f.types[v], at)?
    }
    expect(&result, &f.result, at)?;
    let order = ownership::order(f)?;
    for &id in &order {
        let b = &f.blocks[id];
        let Some(mut state) = incoming[id].take() else {
            if b.code.is_empty() && matches!(b.end, End::Fail) {
                continue;
            }
            return Err(invalid(at, "unreachable executable block"));
        };
        state.owned.extend(b.params.iter());
        state.release(&b.discard, at)?;
        for i in &b.code {
            if i.args.iter().any(|x| !state.owned.contains(&x.reg())) {
                return Err(invalid(i.at, "undefined operand"));
            }
            if let Op::Construct { reuse: Some(x), .. } = &i.op
                && !state.owned.contains(&x.reg())
            {
                return Err(invalid(i.at, "invalid reuse candidate"));
            }
            operation(w, m, f, i, &state, specialization)?;
            effects::check(&permitted, f, m, i)?;
            match &i.op {
                Op::Direct(_) | Op::Invoke(_) | Op::Apply => state.reusable.clear(),
                Op::Project(Some(_), _) => {
                    state.reusable.insert(i.args[0].reg());
                }
                _ => {}
            }
            for &v in &i.args {
                state.use_value(v, i.at)?
            }
            if let Op::Construct { reuse: Some(r), .. } = &i.op {
                state.use_value(*r, i.at)?
            }
            if !i.unused {
                state.owned.insert(i.dst);
            }
        }
        match &b.end {
            End::Unset => return Err(invalid(at, "missing terminator")),
            End::Fail => state.finish(at)?,
            End::Return(v) => {
                state.use_value(*v, at)?;
                let actual = &f.types[v.reg()];
                coerce(&f.result, actual, at)?;
                state.finish(at)?
            }
            End::Jump(e) => {
                state.reusable.clear();
                state.send(e, f, &mut incoming)?;
            }
            End::Branch(test, v, a, b) => {
                state.use_value(*v, at)?;
                let t = &f.types[v.reg()];
                let mut yes = state.clone();
                match test {
                    Test::True => expect(&Ty::name("bool"), t, at)?,
                    Test::Tag(n) => {
                        let fields = fields(w, t, Some(n), at)?;
                        if yes.owned.contains(&v.reg()) {
                            yes.tags.insert(v.reg(), n.clone());
                            if !fields.is_empty() {
                                yes.reusable.insert(v.reg());
                            }
                        }
                    }
                    Test::Literal(s) => literal(s, t, at)?,
                }
                yes.send(a, f, &mut incoming)?;
                state.reusable.clear();
                state.send(b, f, &mut incoming)?
            }
        }
    }
    coverage::verify(f, w, &order)
}
