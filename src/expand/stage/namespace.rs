//! The compiler's reflection data lives outside the source namespace.
//! Resolve the library's own free names independently of the importing
//! program. For user helpers a declared program name shadows the fallback.
use super::*;

const PREFIX: &str = "#reflection.";
pub(super) fn meta(name: &str) -> Ty {
    Ty::name(format!("{PREFIX}{name}"))
}

pub(super) fn declarations() -> Result<Vec<Data>> {
    Ok(parse::parse_file(include_str!("../../../stdlib/reflection.eidos"), PREFIX, 0)?.data)
}

impl Stage {
    pub(super) fn qualify(&self, ty: &Ty, head: &Header, api: bool) -> Ty {
        ty.transform(&mut |part| {
            if let Ty::App(f, x) = part
                && **f == Ty::name("Syntax")
                && matches!(x.as_ref(),Ty::Name(n) if matches!(n.as_str(),"Expr"|"Tokens"))
            {
                return Some(syntax(x.root()));
            }
            let Ty::Name(name) = part else {
                return None;
            };
            let internal = meta(name.strip_prefix("Reflection.").unwrap_or(name));
            if !self.world.data.contains_key(internal.root()) {
                return None;
            }
            let current = crate::world::resolve_path(&head.module, name, |key| {
                self.world.data.contains_key(key)
            });
            (api || head.source.is_some() || !self.world.data.contains_key(&current))
                .then_some(internal)
        })
    }

    fn constructor(&self, name: &mut String, head: &Header) {
        let raw = name.trim_start_matches("::");
        if !raw.starts_with(|c: char| c.is_ascii_uppercase()) {
            return;
        }
        let key = format!("{PREFIX}{}", raw.strip_prefix("Reflection.").unwrap_or(raw));
        if self.world.names.contains_key(&key)
            && (head.source.is_some()
                || !self
                    .world
                    .names
                    .contains_key(&self.world.lookup(&head.module, name)))
        {
            *name = format!("::{key}");
        }
    }

    pub(super) fn patterns(&self, patterns: &mut [Pat], head: &Header) {
        for p in patterns {
            match p {
                Pat::Tag(n, fields) => {
                    self.constructor(n, head);
                    self.patterns(fields, head);
                }
                Pat::Tuple(fields) => self.patterns(fields, head),
                _ => (),
            }
        }
    }
    pub(super) fn qualify_node(&self, node: &mut Node, head: &Header) {
        match node {
            Node::Var(n) => self.constructor(n, head),
            Node::Let(p, ann, _, _) => {
                self.patterns(std::slice::from_mut(p), head);
                if let Some(ty) = ann {
                    *ty = self.qualify(ty, head, false);
                }
            }
            Node::Lambda(arms) => {
                for arm in arms {
                    self.patterns(&mut arm.args, head);
                }
            }
            _ => (),
        }
    }
}
