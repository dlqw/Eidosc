use super::*;
mod build;
mod schedule;
use super::dependencies::Discovery;
use std::{collections::BTreeSet, sync::Arc};

type Names = BTreeMap<String, String>;
const MAX_DEPTH: usize = 48;

use super::stage::{Quote, Stage};
use crate::eval::{self, SyntaxHost, Value};
#[derive(Clone)]
pub(crate) struct Expander {
    resources: ResourcesByFile,
    pub(super) graph: bool,
    pub(super) callbacks: bool,
    stage: Arc<Stage>,
    globals: Arc<BTreeSet<String>>,
    bindings: usize,
    generated: Budget,
    compile_only: BTreeSet<usize>,
    pending: BTreeSet<String>,
    deferred: bool,
    discovery: Option<Box<Discovery>>,
}

impl Expander {
    pub(super) fn new(p: &Program, declarations: &World, mut stage: Stage) -> Result<Self> {
        let functions = p
            .functions
            .iter()
            .filter(|f| !matches!(f.body, Body::Macro(_)))
            .map(|f| f.head.path());
        let constructors = p.data.iter().flat_map(|d| {
            d.variants
                .iter()
                .map(|(tag, _)| format!("{}{tag}", d.head.module))
        });
        let methods = p.protocols.iter().flat_map(|proto| {
            proto
                .methods
                .keys()
                .map(|name| format!("{}{name}", proto.head.module))
        });
        let quoted = |prefix: &str| {
            !stage.typed.is_empty()
                && stage.quotes.values().any(|q| {
                    let mut pending = vec![&q.body];
                    while let Some(expr) = pending.pop() {
                        if matches!(&expr.node,Node::Var(n) if n.starts_with(prefix)) {
                            return true;
                        }
                        pending.extend(expr.children());
                    }
                    false
                })
        };
        let graph = quoted("Graph.");
        let callbacks = quoted("Callback.with") || quoted("Callback.invokeScoped");
        for (key, signature) in &mut stage.typed {
            let head = &stage.entries[key];
            *signature =
                declarations.resolve_type(signature, &head.module, head.public, head.at)?;
            declarations.kind(signature, &crate::kind::Kind::Type, &[], head.at)?;
        }
        let pending = p
            .functions
            .iter()
            .filter(|f| matches!(f.body, Body::Macro(_)))
            .map(|f| f.head.path())
            .filter(|k| !stage.entries.contains_key(k) && !stage.derives.contains_key(k))
            .collect();
        Ok(Self {
            pending,
            deferred: false,
            discovery: None,
            resources: p.resources.clone(),
            stage: Arc::new(stage),
            globals: Arc::new(functions.chain(constructors).chain(methods).collect()),
            bindings: 0,
            generated: Budget::default(),
            compile_only: BTreeSet::new(),
            graph,
            callbacks,
        })
    }

    pub(crate) fn observe_typed(&mut self, name: &str, module: &str, e: &Expr) -> Result<()> {
        if let Some(discovery) = self.discovery.as_mut() {
            discovery.typed(name, module, e);
            if self.deferred {
                return Err(
                    Error::new("E502", e.at, "unresolved compile-time dependency")
                        .traced(&e.expansion),
                );
            }
        }
        Ok(())
    }

    pub(super) fn retain_runtime(&self, program: &mut Program) {
        let mut index = 0;
        program.functions.retain(|_| {
            let keep = !self.compile_only.contains(&index);
            index += 1;
            keep
        });
    }

    pub(super) fn derive(
        &mut self,
        declarations: &World,
        d: &Data,
        name: &str,
    ) -> Result<declaration::Generated> {
        let caller = &d.head.module;
        let at = d.head.at;
        let key = crate::world::resolve_path(caller, name, |k| self.stage.derives.contains_key(k));
        declarations.packages.require(caller, &key, at)?;
        let head = self
            .stage
            .derives
            .get(&key)
            .ok_or_else(|| Error::new("E501", at, format!("unknown derivation {name}")))?;
        if !head.public && !head.module.is_empty() && &head.module != caller {
            return Err(Error::new("E401", at, format!("private macro {name}")));
        }
        let origin = Some(Arc::new(Expansion {
            source: head.source,
            name: head.path(),
            module: head.module.clone(),
            definition: head.at,
            depth: 1,
            parent: None,
        }));
        self.generated.enter(&origin);
        let input = reflect::inspect(
            declarations,
            caller,
            &Expr::var(at, &d.head.name),
            &origin,
            &mut self.generated,
        )
        .map_err(|err| err.traced(&origin))?;
        let mut host = Host {
            declarations,
            caller,
            globals: &self.globals,
            bindings: &mut self.bindings,
            generated: &mut self.generated,
            quotes: &self.stage.quotes,
            resources: &self.resources,
            origin: &origin,
            at,
        };
        eval::invoke_macro(
            &self.stage.world,
            &self.stage.module,
            &mut host,
            &head.path(),
            vec![input],
            at,
        )
        .and_then(|value| declaration::decode(declarations, d, &value, &mut self.generated))
        .map_err(|mut err| {
            if err.code == "E503" {
                err.at = at;
            }
            err.traced(&origin)
        })
    }
    pub(super) fn expand(
        &mut self,
        declarations: &World,
        e: &mut Expr,
        caller: &str,
        unsafe_scope: bool,
        depth: usize,
    ) -> Result<()> {
        crate::recurse(|| self.visit(declarations, e, caller, unsafe_scope, depth))
            .map_err(|err| err.traced(&e.expansion))
    }

    fn visit(
        &mut self,
        declarations: &World,
        e: &mut Expr,
        caller: &str,
        unsafe_scope: bool,
        depth: usize,
    ) -> Result<()> {
        if self.discovery.is_some() && self.stage.bind_resource(e) {
            return Ok(());
        }
        if matches!(e.node, Node::Quote(_)) {
            return Ok(());
        }
        if let Node::Var(n) = &e.node
            && let Some(site) = &e.expansion
            && let Some(key) = n.strip_prefix("::")
        {
            declarations.packages.require(&site.module, key, e.at)?;
        }
        if matches!(&e.node,Node::Var(n) if n.trim_start_matches("::").starts_with("Graph.")) {
            self.graph = true;
        }
        if matches!(&e.node,Node::Var(n) if matches!(n.trim_start_matches("::"), "Callback.withRegistered" | "Callback.withScoped" | "Callback.invokeScoped"))
        {
            self.callbacks = true;
        }
        if let Node::Unsafe(body) = &mut e.node {
            if e.expansion.is_some() && !unsafe_scope {
                return Err(Error::new(
                    "E401",
                    e.at,
                    "generated unsafe block requires an unsafe caller",
                ));
            }
            return self.expand(declarations, body, caller, true, depth);
        }
        let Node::Macro(name, args) = &mut e.node else {
            return e.visit_mut(&mut |x| self.expand(declarations, x, caller, unsafe_scope, depth));
        };
        if matches!(name.as_str(), "typeName" | "pack" | "eval") {
            return e.visit_mut(&mut |x| self.expand(declarations, x, caller, unsafe_scope, depth));
        }
        let module = e.expansion.as_ref().map_or(caller, |x| x.module.as_str());
        let local = crate::world::resolve_path(module, name, |k| {
            self.stage.entries.contains_key(k) || self.pending.contains(k)
        });
        if self.pending.contains(&local) {
            // Earlier expansion exposed a call that was not visible in
            // the unexpanded program. Reschedule its containing body.
            self.deferred = true;
            return Ok(());
        }
        declarations.packages.require(module, &local, e.at)?;
        let head = self
            .stage
            .entries
            .get(&local)
            .or_else(|| self.stage.entries.get(name))
            .ok_or_else(|| Error::new("E502", e.at, format!("unknown macro {name}")))?;

        if !head.public && !head.module.is_empty() && head.module != caller {
            return Err(Error::new(
                "E401",
                e.at,
                format!("private macro {}", head.path()),
            ));
        }
        let signature = &self.stage.world.names[&head.path()];
        if signature.arity != args.len() {
            return Err(Error::new("E502", e.at, "macro argument count mismatch"));
        }
        for (arg, expected) in args.iter().zip(signature.ty.split(args.len()).0) {
            let kind = if matches!(arg.node, Node::Tokens(_)) {
                "Tokens"
            } else {
                "Expr"
            };
            if stage::syntax(kind) != expected {
                return Err(Error::new(
                    "E502",
                    arg.at,
                    format!("macro expects {expected}"),
                ));
            }
        }
        if self.stage.typed.contains_key(&head.path()) {
            *name = format!("::{}", head.path());
            return e.visit_mut(&mut |x| self.expand(declarations, x, caller, unsafe_scope, depth));
        }
        self.execute(declarations, e, caller, unsafe_scope, depth, &head.clone())
    }

    pub(crate) fn signature(&self, key: &str) -> &Ty {
        &self.stage.typed[key]
    }

    pub(crate) fn fresh(&mut self) -> String {
        self.bindings += 1;
        format!("#argument{}", self.bindings)
    }

    pub(crate) fn typed(
        &mut self,
        w: &World,
        e: &mut Expr,
        caller: &str,
        unsafe_scope: bool,
        depth: usize,
    ) -> Result<()> {
        let Node::Macro(key, _) = &e.node else {
            unreachable!()
        };
        let head = self.stage.entries[key.trim_start_matches("::")].clone();
        self.execute(w, e, caller, unsafe_scope, depth, &head)
    }

    fn execute(
        &mut self,
        declarations: &World,
        e: &mut Expr,
        caller: &str,
        unsafe_scope: bool,
        depth: usize,
        head: &Header,
    ) -> Result<()> {
        let Node::Macro(_, args) = &e.node else {
            unreachable!()
        };
        let depth = depth.max(e.expansion.as_ref().map_or(0, |site| site.depth));
        let origin = Some(Arc::new(Expansion {
            source: head.source,
            name: head.path(),
            module: head.module.clone(),
            definition: head.at,
            depth: depth + 1,
            parent: e.expansion.clone(),
        }));
        self.generated.enter(&origin);
        if depth >= MAX_DEPTH {
            return Err(self
                .generated
                .diagnostic(
                    e.at,
                    format_args!("macro expansion depth exceeds {MAX_DEPTH}"),
                )
                .traced(&origin));
        }
        if self.stage.typed.contains_key(&head.path()) {
            // By-value arguments generate a local, a binding and its pattern.
            self.generated
                .reserve(3 * args.len(), e.at)
                .map_err(|err| err.traced(&origin))?;
        }
        let mut host = Host {
            declarations,
            caller,
            globals: &self.globals,
            bindings: &mut self.bindings,
            generated: &mut self.generated,
            quotes: &self.stage.quotes,
            resources: &self.resources,
            origin: &origin,
            at: e.at,
        };
        *e = eval::expand_macro(
            &self.stage.world,
            &self.stage.module,
            &mut host,
            &head.path(),
            args,
            e.at,
        )
        .map_err(|mut err| {
            if err.code == "E503" {
                err.at = e.at;
            }
            err.traced(&origin)
        })?;
        self.expand(declarations, e, caller, unsafe_scope, depth + 1)
    }
}

struct Host<'a> {
    resources: &'a ResourcesByFile,
    declarations: &'a World,
    caller: &'a str,
    globals: &'a BTreeSet<String>,
    bindings: &'a mut usize,
    generated: &'a mut Budget,
    quotes: &'a BTreeMap<String, Quote>,
    origin: &'a OriginTrace,
    at: usize,
}

impl SyntaxHost for Host<'_> {
    fn construct(&mut self, op: &str, args: &[Value], at: usize) -> Result<Value> {
        match (op, args) {
            (key, [Value::Text(name)]) if key.starts_with("Syntax.#resource") => {
                let offset = key["Syntax.#resource".len()..].parse::<usize>().unwrap();
                let contents = self
                    .resources
                    .get(&offset)
                    .and_then(|r| r.get(name.as_ref()))
                    .ok_or_else(|| {
                        Error::new("E502", at, format!("undeclared macro resource {name}"))
                    })?;
                return Ok(Value::Text(contents.as_str().into()));
            }
            ("Syntax.fail", [Value::Text(msg)]) => {
                return Err(Error::new("E502", self.at, msg.as_ref()));
            }
            ("Syntax.integer" | "Syntax.text", _) => return self.build(op, args),
            ("Syntax.failDeclaration", [Value::Text(msg)]) => {
                return Err(Error::new("E501", self.at, msg.as_ref()));
            }
            (
                "Syntax.fresh" | "Syntax.tuple" | "Syntax.call" | "Syntax.cases"
                | "Syntax.jsonSkip" | "Syntax.jsonNames" | "Syntax.jsonDefault" | "Syntax.variants"
                | "Syntax.failField" | "Syntax.fieldName" | "Syntax.atField",
                _,
            ) => return self.build(op, args),
            ("Syntax.typeOf", [Value::Syntax(x)]) => {
                if x.ty == Ty::Hole || !x.ty.vars().is_empty() {
                    return Err(Error::new(
                        "E502",
                        x.at,
                        "type information requires a determined by-value parameter",
                    ));
                }
                return Ok(reflect::field(&x.ty));
            }
            ("Syntax.reflect", [Value::Syntax(x)]) => {
                return reflect::inspect(
                    self.declarations,
                    self.caller,
                    x,
                    self.origin,
                    self.generated,
                );
            }
            ("Syntax.isLiteral", [Value::Syntax(x)]) => {
                return Ok(Value::Bool(matches!(x.node, Node::Lit(_))));
            }
            ("Syntax.isIdentifier", [Value::Syntax(x)]) => {
                return Ok(Value::Bool(matches!(x.node, Node::Var(_))));
            }
            (
                "Syntax.split"
                | "Syntax.isEmpty"
                | "Syntax.parse"
                | "Syntax.parsePattern"
                | "Syntax.error",
                [Value::Syntax(x), rest @ ..],
            ) => {
                return self.token_operation(op, x, rest);
            }
            _ => {}
        }
        let quote = self.quotes.get(op);
        let mut origin = self.origin.clone();
        if let Some(q) = quote
            && origin
                .as_ref()
                .is_some_and(|site| site.name != q.head.path())
        {
            origin = Some(Arc::new(Expansion {
                source: q.head.source,
                name: q.head.path(),
                module: q.head.module.clone(),
                definition: q.head.at,
                depth: origin.as_ref().map_or(0, |site| site.depth),
                parent: origin,
            }));
        }
        let mut invocation = Invocation {
            globals: self.globals,
            bindings: self.bindings,
            generated: self.generated,
            origin: &origin,
            at: self.at,
            module: quote.map_or("", |q| &q.head.module),
            inputs: BTreeMap::new(),
        };
        if let ("Syntax.apply", [Value::Syntax(f), Value::Syntax(x)]) = (op, args) {
            invocation.generated.reserve(1, self.at)?;
            invocation.charge(f)?;
            invocation.charge(x)?;
            let mut e = f.as_ref().clone().call(vec![x.as_ref().clone()]);
            e.at = self.at;
            e.expansion = origin;
            return Ok(Value::Syntax(Arc::new(e)));
        }
        if let ("Syntax.bindPattern", [Value::Syntax(param), Value::Syntax(body)]) = (op, args) {
            invocation.generated.reserve(2, self.at)?;
            invocation.charge(param)?;
            invocation.charge(body)?;
            let mut e = bind_pattern(param, body, invocation.bindings)?;
            e.expansion = origin;
            return Ok(Value::Syntax(Arc::new(e)));
        }
        if let ("Syntax.lambda", [Value::Syntax(param), Value::Syntax(body)]) = (op, args) {
            invocation.generated.reserve(2, self.at)?;
            invocation.charge(body)?;
            let mut e = bind(param, body, invocation.bindings)?;
            e.expansion = origin;
            return Ok(Value::Syntax(Arc::new(e)));
        }
        let q = quote.ok_or_else(|| Error::new("E502", at, "invalid syntax operation"))?;
        for (param, arg) in q.params.iter().zip(args) {
            let Value::Syntax(x) = arg else {
                return Err(Error::new("E502", at, "splice requires expression syntax"));
            };
            invocation.inputs.insert(param, x);
        }
        invocation.charge(&q.body)?;
        let mut tree = q.body.clone();
        invocation.instantiate(&mut tree, &Names::new())?;
        Ok(Value::Syntax(Arc::new(tree)))
    }
}
struct Invocation<'a> {
    globals: &'a BTreeSet<String>,
    inputs: BTreeMap<&'a String, &'a Expr>,
    bindings: &'a mut usize,
    generated: &'a mut Budget,
    module: &'a str,
    origin: &'a OriginTrace,
    at: usize,
}
impl Invocation<'_> {
    // Charge splices before cloning them. A doubling template can otherwise
    // exhaust memory before traversal reaches its first expanded leaf.
    fn charge(&mut self, root: &Expr) -> Result<()> {
        self.generated
            .tree(root, self.at)
            .map_err(|err| err.traced(self.origin))
    }
    fn global(&self, n: &str) -> String {
        let key = crate::world::resolve_path(self.module, n, |key| self.globals.contains(key));
        format!("::{key}")
    }
    fn rename(
        &mut self,
        p: &mut Pat,
        local: &mut Names,
        seen: &mut BTreeSet<String>,
    ) -> Result<()> {
        match p {
            Pat::Bind(n) if n != "_" => {
                if !seen.insert(n.clone()) {
                    return Err(
                        Error::new("E103", self.at, format!("duplicate binding {n}"))
                            .traced(self.origin),
                    );
                }
                *self.bindings += 1;
                let new = format!("#macro{}_{n}", self.bindings);
                local.insert(n.clone(), new.clone());
                *n = new;
            }
            Pat::Tag(_, _) | Pat::Tuple(_) => {
                let fields = match p {
                    Pat::Tag(tag, xs) => {
                        *tag = self.global(tag);
                        xs
                    }
                    Pat::Tuple(xs) => xs,
                    _ => unreachable!(),
                };
                for field in fields {
                    self.rename(field, local, seen)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn instantiate(&mut self, e: &mut Expr, env: &Names) -> Result<()> {
        e.at = self.at;
        e.expansion = self.origin.clone();
        match &mut e.node {
            Node::Splice(n) => {
                let input = *self
                    .inputs
                    .get(&*n)
                    .ok_or_else(|| Error::new("E502", self.at, "unknown splice"))?;
                self.charge(input)?;
                *e = input.clone();
            }
            Node::Tokens(t) => {
                t.names = env.clone();
                let mut splices = BTreeMap::new();
                for (name, at) in t.splice_names() {
                    let x = *self
                        .inputs
                        .get(name)
                        .ok_or_else(|| Error::new("E502", at, "unknown token splice"))?;
                    self.charge(x)?;
                    splices.insert(name.clone(), x.clone());
                }
                t.splices = splices;
            }
            Node::Var(n) => *n = env.get(n).cloned().unwrap_or_else(|| self.global(n)),
            Node::Let(p, _, x, b) => {
                self.instantiate(x, env)?;
                let mut local = env.clone();
                self.rename(p, &mut local, &mut BTreeSet::new())?;
                self.instantiate(b, &local)?;
            }
            Node::Lambda(arms) => {
                for a in arms {
                    let mut local = env.clone();
                    let mut seen = BTreeSet::new();
                    for p in &mut a.args {
                        self.rename(p, &mut local, &mut seen)?;
                    }
                    for v in a.guard.iter_mut().chain([&mut a.body]) {
                        self.instantiate(v, &local)?;
                    }
                }
            }
            Node::Macro(name, args) if name == "pack" => {
                for (index, arg) in args.iter_mut().enumerate() {
                    if index != 0 || !matches!(arg.node, Node::Var(_)) {
                        self.instantiate(arg, env)?;
                    }
                }
            }
            _ => e.visit_mut(&mut |x| self.instantiate(x, env))?,
        }
        Ok(())
    }
}

impl Host<'_> {
    fn token_operation(&mut self, op: &str, x: &Expr, args: &[Value]) -> Result<Value> {
        let Node::Tokens(group) = &x.node else {
            return Err(Error::new("E502", x.at, "expected token tree"));
        };
        let mut inv = Invocation {
            globals: self.globals,
            bindings: self.bindings,
            generated: self.generated,
            inputs: group.splices.iter().collect(),
            at: x.at,
            origin: &x.expansion,
            module: x.expansion.as_ref().map_or("", |site| &site.module),
        };
        match (op, args) {
            ("Syntax.isEmpty", []) => Ok(Value::Bool(group.len() == 0)),
            ("Syntax.split", [Value::Text(separator)]) => {
                // A split copies the splice map twice. The lexemes themselves
                // remain shared and the two ranges partition the input.
                inv.charge(x)?;
                inv.generated.reserve(1, x.at)?;
                for splice in group.splices.values() {
                    inv.charge(splice)?;
                }
                let Some((a, b)) = group.split(separator) else {
                    return Ok(Value::tag("None", vec![]));
                };
                let parts = [a, b]
                    .into_iter()
                    .map(|t| {
                        let mut part = Expr::new(t.at(), Node::Tokens(Box::new(t)));
                        part.expansion = x.expansion.clone();
                        Value::Syntax(Arc::new(part))
                    })
                    .collect();
                Ok(Value::tag("Some", vec![Value::Product(parts)]))
            }
            ("Syntax.parse" | "Syntax.parsePattern", []) => {
                let mut parsed = group.expression()?;
                inv.charge(&parsed)?;
                if x.expansion.is_some() {
                    inv.instantiate(&mut parsed, &group.names)?;
                }
                if op == "Syntax.parsePattern" {
                    build::pattern(parsed.clone())?;
                }
                Ok(Value::Syntax(Arc::new(parsed)))
            }
            ("Syntax.error", [Value::Text(message)]) => {
                Err(Error::new("E502", group.at(), message.as_ref()))
            }
            _ => Err(Error::new("E502", group.at(), "invalid syntax operation")),
        }
    }
}

fn bind(param: &Expr, body: &Expr, bindings: &mut usize) -> Result<Expr> {
    let Node::Var(name) = &param.node else {
        return Err(Error::new("E502", param.at, "expected binding identifier"));
    };
    if param.expansion.is_none() && name.contains('.') {
        return Err(Error::new(
            "E502",
            param.at,
            "binding requires a local name",
        ));
    }
    bind_pattern(param, body, bindings)
}

fn bind_pattern(param: &Expr, body: &Expr, bindings: &mut usize) -> Result<Expr> {
    // Generated token trees qualify identifiers during instantiation. Freshen
    // each binder, preserving constructor paths and the origin of each splice.
    type LocalNames = BTreeMap<String, (Arc<Expansion>, String)>;
    fn prepare(x: &mut Expr, bindings: &mut usize, names: &mut LocalNames) -> Result<()> {
        match &mut x.node {
            Node::Var(name) => {
                let local = name.rsplit('.').next().unwrap().trim_start_matches("::");
                if local.starts_with(|c: char| c.is_ascii_uppercase()) {
                    return Ok(());
                }
                if local == "_" {
                    *name = "_".into();
                } else if let Some(site) = &x.expansion {
                    let (_, fresh) = names.entry(name.clone()).or_insert_with(|| {
                        *bindings += 1;
                        (site.clone(), format!("#macro{}_param", bindings))
                    });
                    *name = fresh.clone();
                }
            }
            Node::Tuple(args) | Node::Call(_, args) => {
                for arg in args {
                    prepare(arg, bindings, names)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn rename(x: &mut Expr, names: &LocalNames) -> Result<()> {
        if let Node::Var(n) = &mut x.node
            && let Some((site, fresh)) = names.get(n)
            && x.expansion.as_ref().is_some_and(|s| Arc::ptr_eq(site, s))
        {
            *n = fresh.clone();
        }
        x.visit_mut(&mut |child| rename(child, names))
    }
    let mut param = param.clone();
    let mut names = LocalNames::new();
    prepare(&mut param, bindings, &mut names)?;
    let mut body = body.clone();
    if !names.is_empty() {
        rename(&mut body, &names)?;
    }
    Ok(Expr::lambda(param.at, vec![build::pattern(param)?], body))
}
