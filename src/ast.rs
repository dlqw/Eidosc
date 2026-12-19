use crate::types::Ty;
use std::collections::BTreeMap;
use std::sync::Arc;

pub type OriginTrace = Option<Arc<Expansion>>;

#[derive(Debug, Clone, PartialEq)]
pub struct Expansion {
    pub depth: usize,
    pub source: Option<(&'static str, &'static str)>,
    pub name: String,
    pub module: String,
    pub definition: usize,
    pub parent: OriginTrace,
}

pub type Result<T> = std::result::Result<T, Error>;
#[derive(Debug, Clone)]
pub struct Error {
    pub code: &'static str,
    pub at: usize,
    pub message: String,
    pub(crate) expansion: OriginTrace,
}
impl Error {
    pub fn new(code: &'static str, at: usize, message: impl Into<String>) -> Self {
        Self {
            code,
            at,
            message: message.into(),
            expansion: None,
        }
    }
    pub(crate) fn traced(mut self, origin: &OriginTrace) -> Self {
        if self.expansion.is_none() {
            self.expansion = origin.clone();
        }
        self
    }
    pub fn render(&self, path: &str, source: &str) -> String {
        self.render_with(|at| (path, source, at))
    }
    pub(crate) fn render_with<'a>(
        &self,
        locate: impl Fn(usize) -> (&'a str, &'a str, usize),
    ) -> String {
        let (path, source, at) = locate(self.at);
        let prefix = &source[..source.floor_char_boundary(at)];
        let line = prefix.matches('\n').count() + 1;
        let col = prefix.rsplit('\n').next().unwrap_or("").chars().count();
        let context = source.lines().nth(line - 1).unwrap_or("");
        let mut out = format!(
            "{path}:{line}:{} [{}] {}\n{context}\n{}^",
            col + 1,
            self.code,
            self.message,
            " ".repeat(col)
        );
        if self.code == "E003" {
            let width = source[prefix.len()..]
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
                .count();
            out.push_str(&"~".repeat(width.saturating_sub(1)));
        }
        let mut trace = self.expansion.as_deref();
        while let Some(site) = trace {
            use std::fmt::Write;
            let (path, source, at) = match site.source {
                Some((path, source)) => (path, source, site.definition),
                None => locate(site.definition),
            };
            let prefix = &source[..source.floor_char_boundary(at)];
            let line = prefix.matches('\n').count() + 1;
            let col = prefix.rsplit('\n').next().unwrap_or("").chars().count() + 1;
            write!(
                out,
                "\n  expanded from @{} defined at {path}:{line}:{col}",
                site.name
            )
            .unwrap();
            trace = site.parent.as_deref();
        }
        out
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}] {}", self.code, self.message)
    }
}
impl std::error::Error for Error {}

#[derive(Default, Clone, Debug)]
pub struct Program {
    pub modules: BTreeMap<String, usize>,
    pub packages: Arc<PackageScope>,
    pub resources: ResourcesByFile,
    pub functions: Vec<Function>,
    pub data: Vec<Data>,
    pub protocols: Vec<Protocol>,
    pub instances: Vec<Instance>,
}
impl Program {
    pub(crate) fn check_library_modules(&self, library: &Program) -> Result<()> {
        for name in library.modules.keys() {
            if let Some(&at) = self.modules.get(name) {
                return Err(Error::new(
                    "E401",
                    at,
                    format!(
                        "module {} belongs to the standard library",
                        name.trim_end_matches('.')
                    ),
                ));
            }
        }
        Ok(())
    }
}

#[derive(Default, Clone, Debug, PartialEq)]
pub struct PackageScope {
    roots: std::collections::BTreeSet<String>,
    declared: std::collections::BTreeSet<String>,
}
impl PackageScope {
    pub fn new(p: &Program, roots: impl Iterator<Item = String>) -> Self {
        let mut scope = Self {
            roots: roots.collect(),
            ..Self::default()
        };
        if scope.roots.is_empty() {
            return scope;
        }
        scope
            .declared
            .extend(p.functions.iter().map(|f| f.head.path()));
        for data in &p.data {
            scope.declared.insert(data.head.path());
            scope.declared.extend(
                data.variants
                    .iter()
                    .map(|(tag, _)| format!("{}{tag}", data.head.module)),
            );
        }
        for proto in &p.protocols {
            scope.declared.insert(proto.head.path());
            scope.declared.extend(
                proto
                    .methods
                    .keys()
                    .map(|name| format!("{}{name}", proto.head.module)),
            );
        }
        scope
    }
    pub(crate) fn owner<'a>(&self, module: &'a str) -> &'a str {
        let mut prefix = module.trim_end_matches('.');
        while !prefix.is_empty() && !self.roots.contains(prefix) {
            prefix = prefix.rsplit_once('.').map_or("", |(parent, _)| parent);
        }
        prefix
    }

    /// Dependency packages can refer to their own modules and dependencies.
    /// Prelude and compiler-provided declarations are outside this index.
    pub fn require(&self, module: &str, key: &str, at: usize) -> Result<()> {
        if self.roots.is_empty() || !self.declared.contains(key) {
            return Ok(());
        }
        let prefix = self.owner(module);
        if !prefix.is_empty() && !key.strip_prefix(prefix).is_some_and(|s| s.starts_with('.')) {
            return Err(Error::new(
                "E401",
                at,
                format!("{key} is outside package {prefix}"),
            ));
        }
        Ok(())
    }
}
pub(crate) type ResourcesByFile = BTreeMap<usize, Arc<BTreeMap<String, String>>>;
pub type Attrs = BTreeMap<String, Vec<String>>;
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Header {
    pub source: Option<(&'static str, &'static str)>,
    pub at: usize,
    pub name: String,
    pub module: String,
    pub public: bool,
    pub attrs: Attrs,
}
impl Header {
    /// Library visibility enables name lookup. Only the user's public
    /// declarations and explicit SIMD contracts seed native code generation.
    pub(crate) fn native_root(&self) -> bool {
        (self.source.is_none() && self.public)
            || self.has("requireSimd")
            || self.has("export")
            || self.has("host")
    }

    pub(crate) fn address_declaration(&self) -> bool {
        self.has("storage") || self.has("linkAddress") || self.has("utf8z") || self.has("utf16z")
    }

    pub fn path(&self) -> String {
        format!("{}{}", self.module, self.name)
    }
    pub fn has(&self, key: &str) -> bool {
        self.attrs.contains_key(key)
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Data {
    pub head: Header,
    pub recursive: bool,
    pub opaque: bool,
    pub params: Vec<String>,
    pub variants: Vec<(String, Vec<Ty>)>,
    pub field_names: Vec<Vec<Option<String>>>,
    pub field_positions: Vec<Vec<usize>>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Protocol {
    pub head: Header,
    pub param: String,
    pub kind: crate::kind::Kind,
    pub methods: BTreeMap<String, Method>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Method {
    pub signature: Ty,
    pub requires: Vec<Bound>,
}
#[derive(Clone, Debug)]
pub struct Instance {
    pub module: String,
    pub at: usize,
    pub class: String,
    pub target: Ty,
    pub requires: Vec<Bound>,
    pub methods: Vec<Function>,
}
pub type Bound = (String, Ty);
#[derive(Clone, Debug, PartialEq)]
pub struct Function {
    pub head: Header,
    pub sig: Option<Ty>,
    pub requires: Vec<Bound>,
    pub body: Body,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    Arms(Vec<Arm>),
    Macro(Vec<Arm>),
    Foreign,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Arm {
    pub args: Vec<Pat>,
    pub guard: Option<Expr>,
    pub body: Expr,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Pat {
    Bind(String),
    Lit(String),
    Tuple(Vec<Pat>),
    Tag(String, Vec<Pat>),
}
impl Pat {
    pub fn names(&self, into: &mut Vec<String>) {
        match self {
            Self::Bind(x) if x != "_" => into.push(x.clone()),
            Self::Tuple(ps) | Self::Tag(_, ps) => {
                for p in ps {
                    p.names(into)
                }
            }
            _ => {}
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    pub at: usize,
    pub expansion: OriginTrace,
    pub node: Node,
    pub ty: Ty,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Lit(String),
    Var(String),
    Tuple(Vec<Expr>),
    Array(Vec<Expr>),
    Vector(Vec<Expr>),
    Op(String, Box<Expr>, Box<Expr>),
    Call(Box<Expr>, Vec<Expr>),
    Update(Box<Expr>, Vec<(String, usize, Expr)>),
    Lambda(Vec<Arm>),
    Let(Pat, Option<Ty>, Box<Expr>, Box<Expr>),
    Try(Box<Expr>),
    Unsafe(Box<Expr>),
    Macro(String, Vec<Expr>),
    Tokens(Box<crate::parse::Tokens>),
    Quote(Box<Expr>),
    Splice(String),
}
impl Expr {
    pub fn new(at: usize, node: Node) -> Self {
        Self {
            at,
            node,
            expansion: None,
            ty: Ty::Hole,
        }
    }
    pub fn var(at: usize, n: impl Into<String>) -> Self {
        Self::new(at, Node::Var(n.into()))
    }
    pub fn call(self, args: Vec<Expr>) -> Self {
        Self::new(self.at, Node::Call(Box::new(self), args))
    }
    pub fn bind(self, p: Pat, body: Expr) -> Self {
        Self::new(self.at, Node::Let(p, None, Box::new(self), Box::new(body)))
    }
    pub fn lambda(at: usize, args: Vec<Pat>, body: Expr) -> Self {
        Self::new(
            at,
            Node::Lambda(vec![Arm {
                args,
                guard: None,
                body,
            }]),
        )
    }
    /// All inputs are already at the required types, so a fully applied
    /// anonymous match needs no calling-convention or coercion adapter.
    pub(crate) fn immediate_match(&self) -> Option<(&[Arm], &[Expr])> {
        let Node::Call(f, args) = &self.node else {
            return None;
        };
        let Node::Lambda(arms) = &f.node else {
            return None;
        };
        if arms[0].args.len() != args.len()
            || !f
                .ty
                .split(args.len())
                .0
                .iter()
                .zip(args)
                .all(|(t, v)| t == &v.ty)
        {
            return None;
        }
        Some((arms, args))
    }
    pub fn children(&self) -> Vec<&Expr> {
        use Node::*;
        match &self.node {
            Tuple(xs) | Array(xs) | Vector(xs) | Macro(_, xs) => xs.iter().collect(),
            Op(_, x, y) | Let(_, _, x, y) => vec![x, y],
            Call(f, xs) => std::iter::once(f.as_ref()).chain(xs).collect(),
            Update(base, edits) => std::iter::once(base.as_ref())
                .chain(edits.iter().map(|(_, _, value)| value))
                .collect(),
            Lambda(arms) => arms
                .iter()
                .flat_map(|a| a.guard.iter().chain([&a.body]))
                .collect(),
            Try(x) | Unsafe(x) | Quote(x) => vec![x],
            Tokens(group) => group.splices.values().collect(),
            _ => vec![],
        }
    }
    pub fn visit_mut(&mut self, visit: &mut impl FnMut(&mut Expr) -> Result<()>) -> Result<()> {
        use Node::*;
        match &mut self.node {
            Tuple(xs) | Array(xs) | Vector(xs) | Macro(_, xs) => {
                for x in xs {
                    visit(x)?
                }
            }
            Op(_, x, y) | Let(_, _, x, y) => {
                visit(x)?;
                visit(y)?
            }
            Call(f, xs) => {
                visit(f)?;
                for x in xs {
                    visit(x)?
                }
            }
            Update(base, edits) => {
                visit(base)?;
                for (_, _, value) in edits {
                    visit(value)?
                }
            }
            Lambda(arms) => {
                for a in arms {
                    if let Some(g) = &mut a.guard {
                        visit(g)?
                    }
                    visit(&mut a.body)?
                }
            }
            Try(x) | Unsafe(x) | Quote(x) => visit(x)?,
            _ => {}
        }
        Ok(())
    }
}
