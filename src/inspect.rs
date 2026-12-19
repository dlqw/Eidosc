//! Human-readable, post-expansion definitions. Internal identifiers remain
//! visible so capture boundaries can be inspected directly.
use crate::{ast::*, world::World};
use std::fmt::{self, Display, Write};

fn list<T: Display>(values: &[T]) -> String {
    values
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}
impl Display for Pat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bind(n) | Self::Lit(n) => write!(f, "{n}"),
            Self::Tuple(ps) => write!(f, "({})", list(ps)),
            Self::Tag(n, fields) if fields.is_empty() => write!(f, "{n}"),
            Self::Tag(n, fields) => write!(f, "{n}({})", list(fields)),
        }
    }
}
impl Display for Arm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "({})", list(&self.args))?;
        if let Some(guard) = &self.guard {
            write!(f, " if ({guard})")?
        }
        write!(f, " => {}", self.body)
    }
}
impl Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.node {
            Node::Lit(x) | Node::Var(x) => write!(f, "{x}"),
            Node::Tuple(xs) => write!(f, "({})", list(xs)),
            Node::Array(xs) => write!(f, "[{}]", list(xs)),
            Node::Vector(xs) => write!(f, "{}([{}])", self.ty.root(), list(xs)),
            Node::Call(g, xs) => write!(f, "{g}({})", list(xs)),
            Node::Op(op, a, b) => write!(f, "({a} {op} {b})"),
            Node::Let(p, _, v, b) => write!(f, "{{ {p} := {v}; {b} }}"),
            Node::Lambda(arms) => write!(f, "match {{ {} }}", list(arms)),
            Node::Try(x) => write!(f, "{x}?"),
            Node::Update(base, edits) => {
                let items: Vec<_> = edits.iter().map(|(k, _, x)| format!("{k} = {x}")).collect();
                write!(f, "{base} with {{ {} }}", list(&items))
            }
            Node::Unsafe(x) => write!(f, "unsafe {{ {x} }}"),
            Node::Macro(n, xs) => write!(f, "@{n}({})", list(xs)),
            Node::Quote(x) => write!(f, "quote {{ {x} }}"),
            Node::Splice(n) => write!(f, "${n}"),
            Node::Tokens(group) => write!(f, "{{ {} }}", group.text()),
        }
    }
}
impl World {
    pub fn expanded(&self) -> String {
        let mut out = String::new();
        for (name, f) in &self.functions {
            let Body::Arms(arms) = &f.body else { continue };
            let label =
                if let Some((i, method)) = name.strip_prefix('#').and_then(|s| s.split_once(':')) {
                    let inst = &self.instances[i.parse::<usize>().unwrap()];
                    format!("{}({}).{method}", inst.class, inst.target)
                } else {
                    name.clone()
                };
            writeln!(out, "{label} :: {} {{", self.names[name].signature()).unwrap();
            for arm in arms {
                writeln!(out, "    {arm},").unwrap()
            }
            writeln!(out, "}}\n").unwrap()
        }
        out
    }
}
