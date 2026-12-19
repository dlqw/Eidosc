//! Flat parent indices keep long let chains out of the JSON recursion limit.
//! Locations are UTF-16 token anchors in the open buffer, before macro expansion.
use super::*;
use crate::ast::{Arm, Body, Expr, Function, Node, Pat};
use crate::parse::index::{Index, partial};
use crate::types::Ty;

struct Tree<'a> {
    index: &'a Index,
    anchors: BTreeMap<usize, (usize, usize, usize)>,
    nodes: Vec<Value>,
    modules: BTreeMap<String, usize>,
}
impl Tree<'_> {
    fn add(&mut self, parent: usize, at: usize, kind: &str, label: impl AsRef<str>) -> usize {
        let (start, end, line) = self.anchors.get(&at).copied().unwrap_or_default();
        let i = self.nodes.len();
        self.nodes.push(json!({"parent":parent,"kind":kind,"label":label.as_ref(),"start":start,"end":end,"line":line}));
        i
    }
    fn parent(&self, module: &str) -> usize {
        self.modules.get(module).copied().unwrap_or(0)
    }
    fn function(&mut self, parent: usize, f: &Function) {
        let kind = match f.body {
            Body::Macro(_) => "Macro",
            Body::Foreign => "Extern",
            _ => "Function",
        };
        let i = self.add(parent, f.head.at, kind, &f.head.name);
        for (name, args) in &f.head.attrs {
            self.add(
                i,
                f.head.at,
                "Attribute",
                format!("{name}({})", args.join(", ")),
            );
        }
        if let Some(sig) = &f.sig {
            self.add(i, f.head.at, "Signature", sig.to_string());
        }
        for (name, ty) in &f.requires {
            self.add(i, f.head.at, "Constraint", format!("{name}({ty})"));
        }
        if let Body::Macro(arms) | Body::Arms(arms) = &f.body {
            self.arms(i, arms)
        }
    }
    fn arms(&mut self, parent: usize, arms: &[Arm]) {
        for arm in arms {
            let label = arm.args.iter().map(pattern).collect::<Vec<_>>().join(", ");
            let i = self.add(parent, arm.body.at, "Arm", format!("({label})"));
            if let Some(g) = &arm.guard {
                let guard = self.add(i, g.at, "Guard", "if");
                self.expr(guard, g);
            }
            self.expr(i, &arm.body);
        }
    }
    fn expr(&mut self, parent: usize, e: &Expr) {
        use Node::*;
        let (kind, label) = match &e.node {
            Lit(s) => ("Literal", s.clone()),
            Var(s) => ("Variable", s.clone()),
            Op(s, ..) => ("Operator", s.clone()),
            Macro(s, _) => ("Expand", s.clone()),
            Splice(s) => ("Splice", s.clone()),
            Let(p, ty, ..) => (
                "Let",
                ty.as_ref()
                    .map_or_else(|| pattern(p), |t| format!("{}: {t}", pattern(p))),
            ),
            Tuple(xs) => ("Tuple", xs.len().to_string()),
            Array(xs) => ("Array", xs.len().to_string()),
            Vector(xs) => ("Vector", xs.len().to_string()),
            Call(f, _) => (
                "Call",
                if let Var(name) = &f.node {
                    name.clone()
                } else {
                    String::new()
                },
            ),
            Lambda(_) => ("Lambda", String::new()),
            Try(_) => ("Try", "?".into()),
            Update(_, edits) => ("Update", edits.len().to_string()),
            Unsafe(_) => ("Unsafe", String::new()),
            Tokens(_) => ("Tokens", String::new()),
            Quote(_) => ("Quote", String::new()),
        };
        let i = self.add(parent, e.at, kind, label);
        crate::recurse(|| {
            if let Lambda(arms) = &e.node {
                self.arms(i, arms)
            } else {
                for child in e.children() {
                    self.expr(i, child)
                }
            }
        });
    }
    fn member(&self, path: &str, kind: u8, after: usize) -> usize {
        self.index
            .declarations
            .iter()
            .find(|d| d.kind == kind && d.at > after && d.path == path)
            .map_or(after, |d| d.at)
    }
}
fn pattern(p: &Pat) -> String {
    match p {
        Pat::Bind(n) | Pat::Lit(n) => n.clone(),
        Pat::Tag(n, ps) if ps.is_empty() => n.clone(),
        Pat::Tuple(ps) | Pat::Tag(_, ps) => {
            let name = if let Pat::Tag(n, _) = p {
                n.as_str()
            } else {
                ""
            };
            format!(
                "{name}({})",
                ps.iter().map(pattern).collect::<Vec<_>>().join(", ")
            )
        }
    }
}

pub(super) fn inspect(source: &str, version: i64) -> Value {
    let (index, p) = partial(source, "", 0);
    let mut tree = Tree {
        index: &index,
        anchors: BTreeMap::new(),
        nodes: vec![],
        modules: BTreeMap::new(),
    };
    let (mut byte, mut offset, mut line) = (0, 0, 1);
    for at in index.words.iter().map(|w| w.0).chain([source.len()]) {
        let gap = &source[byte..at];
        offset += gap.encode_utf16().count();
        line += gap.matches('\n').count();
        tree.anchors.insert(at, (offset, offset, line));
        byte = at;
    }
    for (at, word) in &index.words {
        tree.anchors.get_mut(at).unwrap().1 += word.encode_utf16().count();
    }
    tree.add(0, 0, "Program", "");
    for (path, at) in &p.modules {
        let name = path.trim_end_matches('.').rsplit('.').next().unwrap();
        let parent = tree.parent(&path[..path.len() - name.len() - 1]);
        let i = tree.add(parent, *at, "Module", name);
        tree.modules.insert(path.clone(), i);
    }
    for d in &p.data {
        let h = &d.head;
        let i = tree.add(tree.parent(&h.module), h.at, "Union", &h.name);
        for arg in &d.params {
            tree.add(i, h.at, "TypeParameter", arg);
        }
        for (j, (name, fields)) in d.variants.iter().enumerate() {
            let at = tree.member(&format!("{}{name}", h.module), 22, h.at);
            let v = tree.add(i, at, "Constructor", name);
            tree.nodes[v]["arity"] = json!(fields.len());
            for (k, ty) in fields.iter().enumerate() {
                let label = d.field_names[j][k]
                    .as_ref()
                    .map_or_else(|| ty.to_string(), |n| format!("{n}: {ty}"));
                tree.add(v, d.field_positions[j][k], "Field", label);
            }
        }
    }
    for d in &p.protocols {
        let h = &d.head;
        let i = tree.add(tree.parent(&h.module), h.at, "Protocol", &h.name);
        tree.add(i, h.at, "TypeParameter", &d.param);
        for (name, m) in &d.methods {
            let at = tree.member(&format!("{}{name}", h.module), 6, h.at);
            let j = tree.add(i, at, "Method", name);
            let mut ty = &m.signature;
            let mut n = 0;
            while let Ty::Fn(_, _, out) = ty {
                n += 1;
                ty = out;
            }
            tree.nodes[j]["arity"] = json!(n);
            tree.add(j, at, "Signature", m.signature.to_string());
        }
    }
    for d in &p.instances {
        let i = tree.add(
            tree.parent(&d.module),
            d.at,
            "Impl",
            format!("{}({})", d.class, d.target),
        );
        for f in &d.methods {
            tree.function(i, f)
        }
    }
    for f in &p.functions {
        tree.function(tree.parent(&f.head.module), f)
    }
    for error in &index.errors {
        tree.add(0, error.at, "Error", &error.message);
    }
    json!({"nodes":tree.nodes,"version":version,"errors":index.errors.len()})
}
