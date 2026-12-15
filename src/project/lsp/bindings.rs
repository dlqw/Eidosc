//! The lexical parser deliberately leaves macro token trees opaque.
//! Recover bindings introduced with Syntax.lambda from the expanded tree.
//! Scope follows the generated lambda, not the textual order of tokens:
//! the value to the right of a binding can still refer to an outer name.
use crate::{
    ast::{Expr, Node, Pat},
    parse::index::Index,
    types::Ty,
};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Bindings {
    pub types: BTreeMap<usize, Ty>,
    pub definitions: BTreeMap<usize, usize>,
    pub visible: BTreeMap<usize, Vec<usize>>,
}

#[derive(Default)]
struct Scope<'a>(Vec<(&'a str, Option<usize>)>);
impl<'a> Scope<'a> {
    fn shadow(&mut self, p: &'a Pat) {
        match p {
            Pat::Bind(n) => self.0.push((n, None)),
            Pat::Tag(_, ps) | Pat::Tuple(ps) => {
                for p in ps {
                    self.shadow(p);
                }
            }
            _ => {}
        }
    }

    fn lookup(&self, n: &str) -> Option<usize> {
        self.0.iter().rev().find(|(name, _)| *name == n)?.1
    }
}

impl Bindings {
    pub fn collect(&mut self, e: &Expr, file: &Index) {
        self.visit(e, file, &mut Scope::default());
    }
    fn visit<'a>(&mut self, e: &'a Expr, file: &Index, scope: &mut Scope<'a>) {
        crate::recurse(|| self.node(e, file, scope))
    }
    fn node<'a>(&mut self, e: &'a Expr, file: &Index, scope: &mut Scope<'a>) {
        let saved = scope.0.len();
        if saved != 0 && e.expansion.is_none() {
            let mut seen = std::collections::BTreeSet::new();
            let sites = scope
                .0
                .iter()
                .rev()
                .filter(|(name, _)| seen.insert(*name))
                .filter_map(|(_, at)| *at)
                .collect();
            self.visible.insert(e.at, sites);
        }
        match &e.node {
            Node::Var(n) if e.expansion.is_none() && !n.starts_with("#argument") => {
                if e.ty != Ty::Hole {
                    self.types.insert(e.at, e.ty.clone());
                }
                if let Some(at) = scope.lookup(n) {
                    self.definitions.insert(e.at, at);
                }
            }
            Node::Lambda(arms) => {
                for arm in arms {
                    if e.expansion.is_some()
                        && let [Pat::Bind(n)] = arm.args.as_slice()
                        && let Ok(i) = file.words.binary_search_by_key(&e.at, |w| w.0)
                        && file.words[i].1 == n.strip_prefix("#local:").unwrap_or(n)
                        && n != "_"
                    {
                        self.definitions.insert(e.at, e.at);
                        if let Ty::Fn(arg, _, _) = &e.ty {
                            self.types.insert(e.at, arg.as_ref().clone());
                        }
                        scope.0.push((n, Some(e.at)));
                    } else if saved != 0 {
                        for p in &arm.args {
                            scope.shadow(p);
                        }
                    }
                    for child in arm.guard.iter().chain([&arm.body]) {
                        self.visit(child, file, scope);
                    }
                    scope.0.truncate(saved);
                }
            }
            Node::Let(p, _, value, body) => {
                self.visit(value, file, scope);
                if saved != 0 {
                    scope.shadow(p);
                }
                self.visit(body, file, scope);
                scope.0.truncate(saved);
            }
            _ => {
                for child in e.children() {
                    self.visit(child, file, scope);
                }
            }
        }
    }
}
