//! Interpreter for verified IR. Each occupied slot owns exactly one value.
//! Calls in return position replace the current frame, including mutual calls.
use super::*;
use crate::ir::*;
use crate::solve::Solver;
use value::Fields;

#[derive(Clone)]
pub(crate) struct Closure {
    key: String,
    signature: Ty,
    pub(super) captures: Vec<Value>,
    bindings: Solver,
}
struct Call {
    code: Arc<Closure>,
    args: Vec<Value>,
    at: usize,
}
enum Step {
    Done(Value),
    Call(Call),
}
struct Frame<'a> {
    body: &'a FunctionIr,
    slots: Vec<Option<Value>>,
    types: Solver,
}
impl Frame<'_> {
    fn read(&mut self, x: Operand) -> Value {
        let slot = &mut self.slots[x.reg()];
        match x {
            Operand::Dup(_) => slot.clone(),
            Operand::Take(_) => slot.take(),
        }
        .expect("verified ownership")
    }
    fn args(&mut self, xs: &[Operand]) -> Vec<Value> {
        xs.iter().map(|&v| self.read(v)).collect()
    }
    fn release(&mut self, regs: &[Reg]) {
        for &r in regs {
            drop(self.slots[r].take().expect("verified drop"))
        }
    }
    fn ty(&self, r: Reg) -> Ty {
        self.types.resolve(&self.body.types[r])
    }
    fn jump(&mut self, e: &Edge) -> Label {
        self.release(&e.drops);
        for (&v, &p) in e.args.iter().zip(&self.body.blocks[e.target].params) {
            self.slots[p] = Some(self.read(v))
        }
        e.target
    }
    fn test(&mut self, test: &Test, x: Operand, machine: &mut Machine<'_>) -> Flow<bool> {
        let value = self.read(x);
        match test {
            Test::True => Ok(matches!(value, Value::Bool(true))),
            Test::Literal(s) => {
                let t = self.ty(x.reg());
                let lit = Value::lit(s, &t, self.body.at)?;
                Ok(matches!(
                    value::binary("==", value, lit, &t, self.body.at, machine)?,
                    Value::Bool(true)
                ))
            }
            Test::Tag(n) => Ok(matches!(value,Value::Tag(tag,_) if tag==*n)),
        }
    }
    fn construct(&mut self, tag: &str, reuse: Option<Operand>, args: Vec<Value>) -> Value {
        if let Some(cell) = reuse
            && let Value::Tag(_, mut storage) = self.read(cell)
            && let Some(fields) = Arc::get_mut(&mut storage)
        {
            *fields = Fields(args);
            return Value::Tag(tag.into(), storage);
        }
        Value::tag(tag, args)
    }
}

pub fn interpret(
    w: &World,
    module: &Module,
    entry: &str,
    arguments: &[String],
) -> Result<(String, u8)> {
    let mut m = Machine::new(w, false);
    m.arguments = arguments;
    let value = entry_value(&mut m, module, entry)?;
    let result = &module.bodies[entry].result;
    let status = if result == &Ty::name("Process.Status") {
        let Value::Tag(_, fields) = &value else {
            unreachable!("Process.Status must be a tagged value")
        };
        let Value::Int(code, _) = fields[0] else {
            unreachable!("Process.Status must carry a u8")
        };
        code as u8
    } else {
        if result != &Ty::unit() {
            m.output
                .lock()
                .unwrap()
                .push_str(&format!("{}\n", display::Public(&value, m.world)))
        }
        0
    };
    Ok((
        Arc::into_inner(m.output).unwrap().into_inner().unwrap(),
        status,
    ))
}

pub(super) fn entry_value<'a>(
    m: &mut Machine<'a>,
    module: &'a Module,
    entry: &str,
) -> Result<Value> {
    m.module = Some(module);
    let f = module
        .bodies
        .get(entry)
        .ok_or_else(|| Error::new("E200", 0, "unknown entry"))?;
    if f.arity != 1 || f.signature.split(1).0 != [Ty::unit()] {
        return Err(Error::new("E201", 0, "entry must accept ()"));
    }
    let code = Closure {
        key: entry.into(),
        signature: if m.constant {
            f.signature.clone()
        } else {
            m.world.entry_signature(entry)?
        },
        captures: vec![],
        bindings: m.world.solver.isolated(),
    };
    finish(m.invoke_code(Arc::new(code), vec![Value::Product(vec![])], f.at))
}
pub(super) fn macro_value(
    m: &mut Machine<'_>,
    key: &str,
    args: Vec<Value>,
    at: usize,
) -> Result<Value> {
    let code = Closure {
        key: key.into(),
        signature: m.world.names[key].ty.clone(),
        captures: vec![],
        bindings: m.world.solver.isolated(),
    };
    finish(m.invoke_code(Arc::new(code), args, at))
}

impl Machine<'_> {
    pub(super) fn invoke_code(
        &mut self,
        code: Arc<Closure>,
        args: Vec<Value>,
        at: usize,
    ) -> Flow<Value> {
        if self.depth >= EVALUATION_DEPTH {
            return Err(Exit::Error(Error::new(
                "E503",
                at,
                format!("evaluation depth exceeds {EVALUATION_DEPTH}"),
            )));
        }
        self.depth += 1;
        let base = self.profile.as_ref().map_or(0, |p| p.mark());
        let value = crate::recurse(|| self.dispatch(Call { code, args, at }, base));
        if let Some(profile) = &mut self.profile {
            profile.leave(base, self.fuel);
        }
        self.depth -= 1;
        value
    }
    fn dispatch(&mut self, mut call: Call, base: usize) -> Flow<Value> {
        let module = self.module.expect("IR module");
        loop {
            self.step_budget(call.at, 1)?;
            let Call {
                mut code,
                mut args,
                at,
            } = call;
            if self
                .world
                .names
                .get(&code.key)
                .is_some_and(|s| matches!(s.origin, Origin::Method))
            {
                let c = Arc::make_mut(&mut code);
                let class = &self.world.names[&c.key].bounds[0].0;
                if c.signature.dynamic_receiver(class)
                    && let Some(Value::Pack(_, t)) = args.first()
                    && let Ty::Fn(input, _, _) = &mut c.signature
                {
                    **input = (**t).clone();
                    let Value::Pack(v, _) = args.remove(0) else {
                        unreachable!()
                    };
                    args.insert(0, *v);
                }
                c.key = self
                    .world
                    .method(&c.key, &c.signature)
                    .ok_or_else(|| fault(at, "missing protocol evidence"))?;
            }
            let body = module.bodies.get(&code.key);
            let arity = if let Some(f) = body {
                f.arity
            } else if code.key == "#map_array" {
                2
            } else {
                self.world
                    .names
                    .get(&code.key)
                    .ok_or_else(|| fault(at, "missing callable implementation"))?
                    .arity
            };
            if args.len() < arity {
                return Ok(Value::Function(Target::Code(code), args));
            }
            if args.len() != arity {
                return Err(fault(at, "invalid call boundary"));
            }
            let Some(body) = body else {
                let (_, out) = code.signature.split(arity);
                return match self.world.names.get(&code.key).map(|s| &s.origin) {
                    Some(Origin::Constructor(_)) => Ok(Value::tag(&code.key, args)),
                    Some(Origin::Foreign) => {
                        Err(fault(at, "foreign calls require native compilation"))
                    }
                    _ => self.builtin(&code.key, args, &out, at),
                };
            };
            if let Some(profile) = &mut self.profile {
                profile.enter(base, &code.key, self.fuel);
            }
            let Closure {
                captures,
                mut bindings,
                signature,
                ..
            } = Arc::unwrap_or_clone(code);
            if body.signature != signature {
                bindings
                    .unify(&body.signature, &signature, at)
                    .map_err(Exit::Error)?;
            }
            let mut slots = vec![None; body.types.len()];
            for (&p, v) in body.blocks[0]
                .params
                .iter()
                .zip(captures.into_iter().chain(args))
            {
                slots[p] = Some(v)
            }
            let frame = Frame {
                body,
                types: bindings,
                slots,
            };
            match self.run_frame(frame)? {
                Step::Done(v) => return Ok(v),
                Step::Call(next) => call = next,
            }
        }
    }
    // Reuse an owned prefix. After the first shared node, keep one
    // strong reference to the suffix and borrow every node beneath it.
    fn forward_map(&mut self, callback: Value, mut input: Value, at: usize) -> Flow<Value> {
        use Value::{Product, Tag};
        let mut head = Product(vec![]);
        let mut cursor = &mut head;
        while let Tag(name, fields) = &mut input {
            if name != "Cons" {
                break;
            }
            let Some(node) = Arc::get_mut(fields) else {
                break;
            };
            self.step_budget(at, 1)?;
            let next = std::mem::replace(&mut node.0[1], Product(vec![]));
            let item = std::mem::replace(&mut node.0[0], Product(vec![]));
            node.0[0] = self.apply(callback.clone(), item, at, &Ty::unit())?;
            *cursor = input;
            input = next;
            let Tag(_, cell) = cursor else { unreachable!() };
            cursor = &mut Arc::get_mut(cell).unwrap().0[1];
        }
        let mut current = &input;
        while let Tag(name, node) = current {
            if name == "Nil" {
                *cursor = current.clone();
                return Ok(head);
            }
            if name != "Cons" {
                break;
            }
            self.step_budget(at, 1)?;
            let result = self.apply(callback.clone(), node[0].clone(), at, &Ty::unit())?;
            *cursor = Value::tag("Cons", vec![result, Product(vec![])]);
            let Tag(_, cell) = cursor else { unreachable!() };
            cursor = &mut Arc::get_mut(cell).unwrap().0[1];
            current = &node[1];
        }
        Err(fault(at, "invalid List in map"))
    }

    fn run_frame(&mut self, mut frame: Frame<'_>) -> Flow<Step> {
        let mut id = 0;
        let body = frame.body;
        loop {
            let block = &body.blocks[id];
            frame.release(&block.discard);
            for (pos, i) in block.code.iter().enumerate() {
                self.step_budget(i.at, 1)?;
                let step = self.operation(&mut frame, i)?;
                let value = match step {
                    Step::Call(call) => {
                        if pos + 1 == block.code.len()
                            && matches!(block.end,End::Return(Operand::Take(r)) if r==i.dst)
                        {
                            return Ok(Step::Call(call));
                        }
                        self.invoke_code(call.code, call.args, call.at)?
                    }
                    Step::Done(v) => v,
                };
                if !i.unused {
                    frame.slots[i.dst] = Some(value)
                }
            }
            id = match &block.end {
                End::Return(x) => return Ok(Step::Done(frame.read(*x))),
                End::Jump(edge) => frame.jump(edge),
                End::Branch(test, x, a, b) => {
                    let next = if frame.test(test, *x, self)? { a } else { b };
                    frame.jump(next)
                }
                _ => return Err(fault(body.at, "non-exhaustive match")),
            };
        }
    }
    fn operation(&mut self, frame: &mut Frame<'_>, i: &Instruction) -> Flow<Step> {
        use Value::*;
        let at = i.at;
        let mut args = frame.args(&i.args);
        let input = || frame.ty(i.args[0].reg());
        let result = match &i.op {
            Op::Literal(s) => {
                if self.constant && s.starts_with('"') {
                    self.step_budget(at, s.len() - 2)?;
                }
                Value::lit(s, &frame.ty(i.dst), at)?
            }
            Op::Tuple => Product(args),
            Op::Array => Array(Arc::new(args)),
            Op::Vector => Vector(args),
            Op::Construct { tag, reuse } => frame.construct(tag, *reuse, args),
            Op::Binary(op) => {
                let rhs = args.pop().unwrap();
                value::binary(op, args.pop().unwrap(), rhs, &input(), at, self)?
            }
            Op::Project(_, index) => match args.pop().unwrap() {
                Tag(_, mut fields) => match Arc::get_mut(&mut fields) {
                    Some(fs) => fs.0.swap_remove(*index),
                    None => fields[*index].clone(),
                },
                Product(mut xs) => xs.swap_remove(*index),
                _ => return Err(fault(at, "expected product")),
            },
            Op::Invoke(key) => {
                let body = &self.module.expect("IR module").bodies[key];
                let params = args.split_off(args.len() - body.arity);
                let code = Arc::new(Closure {
                    key: key.clone(),
                    signature: frame.types.resolve(&body.signature),
                    captures: args,
                    bindings: frame.types.clone(),
                });
                return Ok(Step::Call(Call {
                    code,
                    args: params,
                    at,
                }));
            }
            Op::Closure(key) => Function(
                Target::Code(Arc::new(Closure {
                    key: key.clone(),
                    signature: frame.ty(i.dst),
                    captures: args,
                    bindings: frame.types.clone(),
                })),
                vec![],
            ),
            Op::Widen | Op::Quantify => args.pop().unwrap(),
            Op::Instantiate => {
                let mut value = args.pop().unwrap();
                let from = frame.ty(i.args[0].reg());
                let to = frame.ty(i.dst);
                let shape = crate::representation::InstanceShape::analyze(
                    &self.world.layouts(),
                    &from,
                    &to,
                    at,
                )
                .map_err(Exit::Error)?;
                if matches!(from, Ty::Fn(..) | Ty::Forall(..))
                    || shape.deferred
                    || !shape.arrows.is_empty()
                {
                    instantiate(self.world, &mut value, to, at)?;
                }
                value
            }
            Op::Direct(_) if i.standard_list_map() => {
                let list = args.pop().unwrap();
                let callback = args.pop().unwrap();
                self.forward_map(callback, list, at)?
            }
            Op::Partial(c) | Op::Direct(c) => {
                let key = match &c.evidence {
                    Evidence::Static(k) => k,
                    _ => &c.name,
                };
                let code = Arc::new(Closure {
                    key: key.clone(),
                    signature: frame.types.resolve(&c.signature),
                    captures: vec![],
                    bindings: self.world.solver.isolated(),
                });
                if matches!(i.op, Op::Partial(_)) {
                    Function(Target::Code(code), args)
                } else {
                    return Ok(Step::Call(Call { code, args, at }));
                }
            }
            Op::Apply => {
                let arg = args.pop().unwrap();
                let Function(Target::Code(code), mut args) = args.pop().unwrap() else {
                    return Err(fault(at, "expected function"));
                };
                args.push(arg);
                return Ok(Step::Call(Call { code, args, at }));
            }
            Op::Pack(_) if input() == frame.ty(i.dst) => args.pop().unwrap(),
            Op::Pack(_) => Pack(Box::new(args.pop().unwrap()), Arc::new(input())),
            Op::TypeName => Text(input().to_string().into()),
        };
        Ok(Step::Done(result))
    }
}

/// Interpreter data has a uniform representation. Specialize just the
/// executable entries and keep the original closure environments alive.
fn instantiate(w: &World, value: &mut Value, ty: Ty, at: usize) -> Flow<()> {
    let mut work = vec![(value, ty)];
    while let Some((value, ty)) = work.pop() {
        match value {
            Value::Function(Target::Code(code), held) => {
                let c = Arc::make_mut(code);
                let (_, rest) = c.signature.split(held.len());
                c.bindings.accept(&ty, &rest, at).map_err(Exit::Error)?;
                c.signature = c.bindings.resolve(&c.signature);
            }
            Value::Tag(name, values) => {
                let fields = w.constructor_fields(&ty, name, at).map_err(Exit::Error)?;
                work.extend(Arc::make_mut(values).0.iter_mut().zip(fields));
            }
            Value::Array(values) => {
                let item = ty.parts().1[0].clone();
                work.extend(Arc::make_mut(values).iter_mut().map(|x| (x, item.clone())));
            }
            Value::Product(values) => {
                let Ty::Tuple(fields) = ty else {
                    return Err(fault(at, "expected a product type"));
                };
                work.extend(values.iter_mut().zip(fields));
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cell(x: &Value) -> &Arc<Fields> {
        let Value::Tag(_, fields) = x else {
            panic!("expected constructor")
        };
        fields
    }
    #[test]
    fn exclusive_head_is_reused_and_shared_tail_is_preserved() {
        let p = crate::CheckedProgram::analyze(include_str!("../../examples/lists.eidos")).unwrap();
        for shared in [false, true] {
            let mut m = Machine::new(&p.0, false);
            m.module = Some(&p.1);
            let code = Arc::new(Closure {
                key: "bumpHead".into(),
                signature: p.1.bodies["bumpHead"].signature.clone(),
                captures: vec![],
                bindings: p.0.solver.isolated(),
            });
            let tail = Value::tag("Nil", vec![]);
            let leaf = Arc::downgrade(cell(&tail));
            let head = Value::tag(
                "Cons",
                vec![Value::Int(1, crate::numeric::Integer::I32), tail],
            );
            let before = Arc::as_ptr(cell(&head));
            let alias = shared.then(|| head.clone());
            let result = finish(m.invoke_code(code, vec![head], 0)).unwrap();
            assert_eq!(before == Arc::as_ptr(cell(&result)), !shared);
            assert_eq!(result.to_string(), "Cons(2, Nil)");
            let after = Arc::downgrade(cell(&result));
            if let Some(old) = alias {
                assert_eq!(old.to_string(), "Cons(1, Nil)");
                assert!(Arc::ptr_eq(cell(&cell(&old)[1]), cell(&cell(&result)[1])));
            }
            drop(result);
            assert!(after.upgrade().is_none());
            assert!(leaf.upgrade().is_none());
        }
    }
    #[test]
    fn reference_and_control_flow_agree() {
        for src in [
            include_str!("../../examples/effects.eidos"),
            include_str!("../../examples/options.eidos"),
            include_str!("../../examples/results.eidos"),
            include_str!("../../examples/polymorphism.eidos"),
            include_str!("../../examples/readings.eidos"),
            include_str!("../../examples/dynamic.eidos"),
        ] {
            let p = crate::CheckedProgram::analyze(src).unwrap();
            assert_eq!(
                p.interpret("main").unwrap(),
                reference(&p.0, "main").unwrap()
            );
        }
    }
}
