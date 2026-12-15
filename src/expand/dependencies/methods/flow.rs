//! Track dictionaries through lexical bindings, aggregate fields, and calls.
//! Unknown consumers still require every indirect use of the protocol.
use super::*;
use crate::solve::Subst;
use crate::world::Origin;
mod callbacks;
mod graph;
use callbacks::{Callbacks, Supply};
use graph::{ESCAPE, Field, Function, Graph, Place, Sink};

#[derive(Clone)]
enum Callable {
    Named(String),
    Lambda(Function),
}

enum Arguments<'a> {
    Source(&'a [Expr]),
    Callback(usize),
}

impl Arguments<'_> {
    fn len(&self) -> usize {
        match self {
            Self::Source(xs) => xs.len(),
            Self::Callback(count) => *count,
        }
    }

    fn literal_index(&self) -> Option<usize> {
        if let Self::Source([_, index, ..]) = self
            && let Node::Lit(s) = &index.node
        {
            s.parse().ok()
        } else {
            None
        }
    }
}

struct Local {
    name: String,
    place: Place,
    callee: Option<Callable>,
}

pub(super) struct Flow<'a> {
    world: &'a World,
    ids: &'a BTreeMap<String, usize>,
    locals: Vec<Local>,
    functions: BTreeMap<String, Function>,
    graph: Graph,
    callbacks: Callbacks,
    packed: Vec<(String, String, Ty, Place)>,
    bodies: BTreeMap<String, Vec<Use>>,
}

impl<'a> Flow<'a> {
    pub(super) fn collect(
        world: &'a World,
        ids: &'a BTreeMap<String, usize>,
    ) -> Result<BTreeMap<String, Vec<Use>>> {
        let mut graph = Graph::new();
        let functions = world
            .functions
            .iter()
            .filter_map(|(name, f)| {
                let Body::Arms(arms) = &f.body else {
                    return None;
                };
                ids.contains_key(name).then(|| {
                    (
                        name.clone(),
                        Function::new(&mut graph, arms[0].args.len(), world.names[name].ty.clone()),
                    )
                })
            })
            .collect();
        let mut flow = Self {
            world,
            ids,
            graph,
            callbacks: Callbacks::default(),
            functions,
            locals: vec![],
            packed: vec![],
            bodies: BTreeMap::new(),
        };
        for (name, f) in &world.functions {
            if let Some(function) = flow.functions.get(name).cloned()
                && let Body::Arms(arms) = &f.body
            {
                flow.arms(name, arms, &function);
                // Selected method bodies may be entered via a dictionary.
                if name.starts_with('#') {
                    flow.graph.copy(function.output, ESCAPE);
                }
            }
        }
        if !flow.packed.is_empty() {
            flow.resolve_callbacks();
        }
        for (owner, class, ty, dest) in std::mem::take(&mut flow.packed) {
            for (sink, scope, ty) in flow.graph.sinks(dest, &owner, &ty)? {
                let demand = flow.demand(sink, &class, &ty);
                flow.bodies.entry(scope).or_default().push(demand);
            }
        }
        Ok(flow.bodies)
    }

    fn demand(&self, sink: Sink, class: &str, ty: &Ty) -> Use {
        if let Sink::Receiver(name) = sink {
            let method = &self.world.names[&name];
            let mut signature = method.ty.clone();
            if method.bounds[0].0 == class
                && let Ty::Fn(input, _, _) = &mut signature
            {
                **input = ty.clone();
                return Use {
                    target: Target::Method(name),
                    ty: signature,
                };
            }
        }
        Use::pack(class, ty)
    }

    fn bind(&mut self, p: &Pat, place: Place, callee: Option<Callable>) {
        match p {
            Pat::Bind(name) if name != "_" => self.locals.push(Local {
                name: name.clone(),
                place,
                callee,
            }),
            Pat::Tag(_, fields) | Pat::Tuple(fields) => {
                let tag = if let Pat::Tag(n, _) = p {
                    Some(n.clone())
                } else {
                    None
                };
                for (i, child) in fields.iter().enumerate() {
                    let field = self.graph.read(place, Field::Product(tag.clone(), i));
                    self.bind(child, field, None);
                }
            }
            _ => {}
        }
    }

    fn arms(&mut self, owner: &str, arms: &[Arm], function: &Function) {
        let start = self.locals.len();
        for arm in arms {
            for (p, &place) in arm.args.iter().zip(&function.inputs) {
                self.bind(p, place, None);
            }
            if let Some(guard) = &arm.guard {
                self.visit(owner, guard, ESCAPE);
            }
            self.visit(owner, &arm.body, function.output);
            self.locals.truncate(start);
        }
    }

    fn reference(&mut self, owner: &str, name: &str, ty: &Ty, dest: Place) -> Option<Callable> {
        if let Some(local) = self.locals.iter().rev().find(|local| local.name == name) {
            self.graph.copy(local.place, dest);
            return local.callee.clone();
        }
        let symbol = self.world.names.get(name)?;
        let target = if matches!(symbol.origin, Origin::Method) {
            Some(Target::Method(name.into()))
        } else if self.ids.contains_key(name) && !symbol.bounds.is_empty() {
            Some(Target::Helper(name.into()))
        } else {
            None
        };
        if let Some(target) = target {
            self.bodies.entry(owner.into()).or_default().push(Use {
                target,
                ty: ty.clone(),
            });
        }
        Some(Callable::Named(name.into()))
    }

    fn function<'b>(&'b self, callee: &'b Callable) -> Option<&'b Function> {
        match callee {
            Callable::Named(n) => self.functions.get(n),
            Callable::Lambda(f) => Some(f),
        }
    }

    // A dictionary created by a polymorphic helper must be specialized
    // at the same call whose return path reaches the method.
    fn binding(&self, declared: &Ty, actual: &Ty) -> Subst {
        if declared == actual {
            return Subst::new();
        }
        let mut solver = self.world.solver.isolated();
        let rename = declared
            .vars()
            .into_iter()
            .map(|v| (v, solver.fresh()))
            .collect::<Subst>();
        if rename.is_empty()
            || solver
                .unify(&declared.substitute(&rename), actual, 0)
                .is_err()
        {
            return Subst::new();
        }
        rename
            .into_iter()
            .filter_map(|(v, fresh)| {
                let ty = solver.resolve(&fresh);
                (ty != fresh && ty != v).then_some((v, ty))
            })
            .collect()
    }

    fn arguments(
        &mut self,
        owner: &str,
        callee: &Callable,
        signature: &Ty,
        args: Arguments,
        dest: Place,
    ) -> Vec<Place> {
        let count = args.len();
        if let Some(f) = self.function(callee).cloned() {
            if f.inputs.len() == count {
                let binding = self.binding(&f.signature, signature);
                return self.graph.invoke(&f, dest, owner, binding);
            }
            self.graph.copy(f.output, ESCAPE);
            return vec![];
        }
        let Callable::Named(name) = callee else {
            return vec![];
        };
        let symbol = &self.world.names[name];
        match &symbol.origin {
            Origin::Method
                if count == 2
                    && name == "map"
                    && self.world.method(name, signature).as_deref() == Some("#map_array") =>
            {
                self.array_loop(name, dest)
            }
            Origin::Method => vec![self.graph.receiver(name)],
            Origin::Constructor(_) if symbol.arity == count => (0..count)
                .map(|i| self.graph.wrap(Field::Product(Some(name.clone()), i), dest))
                .collect(),
            Origin::Builtin if symbol.arity == count => self.builtin(name, args, dest),
            _ => vec![],
        }
    }

    fn builtin(&mut self, name: &str, args: Arguments, dest: Place) -> Vec<Place> {
        match name {
            "filter" | "fold" => self.array_loop(name, dest),
            "get" | "Array.get" | "#graph.atIndex" => {
                let input = self.graph.place();
                let item = self.graph.read(input, Field::Element(args.literal_index()));
                let payload = self
                    .graph
                    .wrap(Field::Product(Some("Some".into()), 0), dest);
                self.graph.copy(item, payload);
                vec![input]
            }
            "Array.replace" => {
                let result = self
                    .graph
                    .wrap(Field::Product(Some("Some".into()), 0), dest);
                let item = self
                    .graph
                    .wrap(Field::Element(args.literal_index()), result);
                vec![result, self.graph.place(), item]
            }
            "Array.append" | "#graph.append" => {
                vec![dest, self.graph.wrap(Field::Element(None), dest)]
            }
            "len" | "Array.size" | "#graph.size" => vec![self.graph.place()],
            _ => vec![],
        }
    }

    fn visit(&mut self, owner: &str, e: &Expr, dest: Place) {
        if let Some(callee) = self.value(owner, e, dest)
            && matches!(e.ty, Ty::Fn(..))
        {
            self.callbacks.supplied.push(Supply {
                owner: owner.into(),
                callee,
                signature: e.ty.clone(),
                dest,
            });
        }
    }

    fn value(&mut self, owner: &str, e: &Expr, dest: Place) -> Option<Callable> {
        crate::recurse(|| {
            match &e.node {
                Node::Var(n) => return self.reference(owner, n, &e.ty, dest),
                Node::Let(p, _, init, body) => {
                    let place = self.graph.place();
                    let callee = self.value(owner, init, place);
                    let start = self.locals.len();
                    self.bind(p, place, callee);
                    let result = self.value(owner, body, dest);
                    self.locals.truncate(start);
                    return result;
                }
                Node::Call(f, args) => {
                    let function = self.graph.place();
                    let inputs = if let Some(callee) = self.value(owner, f, function) {
                        self.arguments(owner, &callee, &f.ty, Arguments::Source(args), dest)
                    } else {
                        let inputs = (0..args.len())
                            .map(|_| self.graph.place())
                            .collect::<Vec<_>>();
                        let apply = self.callback(inputs.clone(), dest);
                        self.graph.copy(function, apply);
                        inputs
                    };
                    for (i, arg) in args.iter().enumerate() {
                        self.visit(owner, arg, inputs.get(i).copied().unwrap_or(ESCAPE));
                    }
                }
                Node::Lambda(arms) => {
                    let function = Function::new(&mut self.graph, arms[0].args.len(), e.ty.clone());
                    self.arms(owner, arms, &function);
                    return Some(Callable::Lambda(function));
                }
                Node::Tuple(items) | Node::Array(items) => {
                    for (i, item) in items.iter().enumerate() {
                        let field = if matches!(e.node, Node::Array(_)) {
                            Field::Element(Some(i))
                        } else {
                            Field::Product(None, i)
                        };
                        let input = self.graph.wrap(field, dest);
                        self.visit(owner, item, input);
                    }
                }
                Node::Op(op, left, right) if op == "orelse" => {
                    let input = self.graph.place();
                    let payload = self
                        .graph
                        .read(input, Field::Product(Some("Some".into()), 0));
                    self.graph.copy(payload, dest);
                    self.visit(owner, left, input);
                    self.visit(owner, right, dest);
                }
                Node::Macro(n, args) if n == "pack" => {
                    if let [class, value] = args.as_slice()
                        && let Node::Var(class) = &class.node
                    {
                        if value.ty == e.ty {
                            self.visit(owner, value, dest);
                        } else {
                            self.packed
                                .push((owner.into(), class.clone(), value.ty.clone(), dest));
                            self.visit(owner, value, ESCAPE);
                        }
                    }
                }
                Node::Quote(_) => {}
                _ => {
                    for child in e.children() {
                        self.visit(owner, child, ESCAPE);
                    }
                }
            }
            None
        })
    }
}
