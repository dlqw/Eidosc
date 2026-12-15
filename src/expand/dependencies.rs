//! Discover free names in the compile-time part of user definitions. An
//! ordinary call needs a declaration in the same stage. Expanding @m needs
//! a previously checked implementation. References inside quotes belong
//! to the caller and must not create dependencies at this stage.
use super::*;
use std::collections::{BTreeSet as Set, VecDeque};

mod methods;
pub(super) use methods::Sources;

type Edges = BTreeMap<usize, Set<usize>>;

#[derive(PartialEq, Default)]
pub(super) struct Dependencies {
    pub layers: Vec<Vec<usize>>,
    pub helpers: Set<usize>,
    pub compile_only: Set<usize>,
}

#[derive(Clone, Default)]
pub(super) struct Discovery {
    ids: BTreeMap<String, usize>,
    macros: BTreeMap<String, usize>,
    scanned: Set<usize>,
    helpers: Set<usize>,
    graph: Graph,
}

#[derive(Clone, Default)]
struct Graph {
    calls: Edges,
    expands: BTreeMap<(usize, usize), (usize, OriginTrace)>,
    needs_library: Set<usize>,
    syntax: Set<usize>,
}

struct Scan<'a> {
    ids: &'a BTreeMap<String, usize>,
    macros: &'a BTreeMap<String, usize>,
    graph: &'a mut Graph,
    module: &'a str,
    owner: usize,
    locals: Vec<String>,
}

impl Scan<'_> {
    fn reference(&mut self, name: &str, expansion: Option<&Expr>) {
        if expansion.is_none() && self.locals.iter().any(|x| x == name) {
            return;
        }
        let ids = if expansion.is_some() {
            self.macros
        } else {
            self.ids
        };
        let module = expansion
            .and_then(|e| e.expansion.as_ref())
            .map_or(self.module, |site| &site.module);
        let key = crate::world::resolve_path(module, name, |k| ids.contains_key(k));
        if let Some(&id) = ids.get(&key) {
            self.graph.calls.entry(self.owner).or_default().insert(id);
            if let Some(e) = expansion {
                self.graph
                    .expands
                    .insert((self.owner, id), (e.at, e.expansion.clone()));
            }
        } else if expansion.is_some() {
            self.graph.needs_library.insert(self.owner);
        } else if key.starts_with("Syntax.") {
            self.graph.syntax.insert(self.owner);
        }
    }

    fn arms(&mut self, arms: &[Arm]) {
        let start = self.locals.len();
        for arm in arms {
            for p in &arm.args {
                p.names(&mut self.locals);
            }
            for e in arm.guard.iter().chain([&arm.body]) {
                self.visit(e);
            }
            self.locals.truncate(start);
        }
    }
    fn visit(&mut self, e: &Expr) {
        crate::recurse(|| match &e.node {
            Node::Var(n) => self.reference(n, None),
            Node::Quote(_) => {
                self.graph.syntax.insert(self.owner);
            }
            Node::Let(p, _, init, body) => {
                self.visit(init);
                let start = self.locals.len();
                p.names(&mut self.locals);
                self.visit(body);
                self.locals.truncate(start);
            }
            Node::Lambda(arms) => self.arms(arms),
            Node::Macro(n, args) if n == "pack" => {
                for x in args.iter().skip(1) {
                    self.visit(x)
                }
            }
            _ => {
                if let Node::Macro(n, _) = &e.node
                    && !matches!(n.as_str(), "eval" | "typeName")
                {
                    self.reference(n, Some(e));
                    // A syntax macro may discard its argument. Only inspect
                    // code remaining after expansion, or by-value arguments
                    // of a resolved typed macro.
                    if !n.starts_with("::") {
                        return;
                    }
                }
                for x in e.children() {
                    self.visit(x)
                }
            }
        })
    }
}

impl Discovery {
    pub fn new(src: &Sources<'_>) -> Result<Self> {
        let p = src.program;
        let mut this = Self::default();
        for (i, f) in p.functions.iter().enumerate() {
            let name = f.head.path();
            if matches!(f.body, Body::Macro(_)) {
                if this.macros.insert(name.clone(), i).is_some() {
                    return Err(Error::new("E502", f.head.at, "duplicate macro"));
                }
                this.ids.insert(name, i);
                this.graph.syntax.insert(i);
            } else {
                this.ids.entry(name).or_insert(i);
            }
        }
        for (i, (key, ..)) in src.methods.iter().enumerate() {
            this.ids.insert(key.clone(), p.functions.len() + i);
        }
        Ok(this)
    }

    fn scan<'a>(&'a mut self, owner: usize, module: &'a str) -> Scan<'a> {
        Scan {
            ids: &self.ids,
            macros: &self.macros,
            graph: &mut self.graph,
            module,
            owner,
            locals: vec![],
        }
    }

    pub fn expanded(&mut self, owner: usize, f: &Function) {
        if let Body::Arms(arms) | Body::Macro(arms) = &f.body {
            self.scan(owner, &f.head.module).arms(arms);
        }
    }

    pub fn typed(&mut self, name: &str, module: &str, e: &Expr) {
        if let Some(&owner) = self.ids.get(name) {
            self.scan(owner, module).visit(e);
        }
    }

    // Preserve earlier edges even after subsequent expansions have erased
    // the original calls. Only new dependencies need a source scan.
    pub fn plan(&mut self, p: &Sources<'_>) -> Result<Dependencies> {
        let mut pending = self
            .macros
            .values()
            .copied()
            .chain(self.graph.calls.values().flatten().copied())
            .collect::<Vec<_>>();
        while let Some(owner) = pending.pop() {
            if !self.scanned.insert(owner) {
                continue;
            }
            let f = p.get(owner);
            match &f.body {
                Body::Macro(_) => (),
                Body::Arms(_) => {
                    if f.sig.as_ref().is_some_and(|ty| {
                        ["Expr", "Tokens"]
                            .iter()
                            .any(|name| ty.contains(&Ty::name("Syntax").app(Ty::name(*name))))
                    }) {
                        self.graph.syntax.insert(owner);
                    }
                    if p.method_key(owner).is_none() {
                        self.helpers.insert(owner);
                    }
                }
                Body::Foreign => {
                    return Err(Error::new(
                        "E401",
                        f.head.at,
                        "foreign function in macro dependency",
                    ));
                }
            }
            self.graph.calls.entry(owner).or_default();
            self.expanded(owner, f);
            pending.extend(&self.graph.calls[&owner]);
        }
        self.graph.schedule(p, self.helpers.clone())
    }
}

impl Graph {
    fn schedule(&self, p: &Sources<'_>, helpers: Set<usize>) -> Result<Dependencies> {
        if !self.expands.is_empty() {
            for group in crate::components::cycles(&self.calls) {
                for &from in &group {
                    for &to in &self.calls[&from] {
                        if group.contains(&to)
                            && let Some((at, origin)) = self.expands.get(&(from, to))
                        {
                            return Err(self.cycle(p, from, to, *at).traced(origin));
                        }
                    }
                }
            }
        }
        let mut parents = Edges::new();
        let mut levels = BTreeMap::new();
        for (&from, targets) in &self.calls {
            levels.insert(from, usize::from(self.needs_library.contains(&from)));
            for &target in targets {
                parents.entry(target).or_default().insert(from);
            }
        }
        let mut compile_only = self.syntax.clone();
        let mut queue = levels.keys().copied().collect::<VecDeque<_>>();
        while let Some(id) = queue.pop_front() {
            for &parent in parents.get(&id).into_iter().flatten() {
                let expansion = self.expands.contains_key(&(parent, id));
                let level = levels[&id] + usize::from(expansion);
                let private =
                    !expansion && compile_only.contains(&id) && compile_only.insert(parent);
                if levels[&parent] < level || private {
                    levels.entry(parent).and_modify(|x| *x = (*x).max(level));
                    queue.push_back(parent);
                }
            }
        }
        let mut layers = vec![vec![]; levels.values().max().copied().unwrap_or(0) + 1];
        for (i, level) in levels {
            layers[level].push(i);
        }
        Ok(Dependencies {
            layers,
            helpers,
            compile_only,
        })
    }

    // Report the shortest path back to this expansion, rather than a list
    // of SCC members (which need not be connected in display order).
    fn cycle(&self, p: &Sources<'_>, from: usize, to: usize, at: usize) -> Error {
        let mut seen = BTreeMap::from([(to, to)]);
        let mut queue = VecDeque::from([to]);
        while let Some(id) = queue.pop_front() {
            if id == from {
                break;
            }
            for &next in &self.calls[&id] {
                if let std::collections::btree_map::Entry::Vacant(v) = seen.entry(next) {
                    v.insert(id);
                    queue.push_back(next);
                }
            }
        }
        let mut path = vec![from];
        while *path.last().unwrap() != to {
            path.push(seen[path.last().unwrap()]);
        }
        path.reverse();
        path.push(to);
        let names = path.iter().map(|&id| p.label(id)).collect::<Vec<_>>();
        Error::new(
            "E502",
            at,
            format!("cross-stage dependency cycle: {}", names.join(" -> ")),
        )
    }
}
