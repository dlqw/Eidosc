//! Generated syntax is budgeted across the complete compilation, including
//! cached declarations. Count a copy before allocating it, even when many
//! entries of an evaluator list refer to the very same syntax handle.
use super::*;

const MAX_NODES: usize = 200_000;
// Track copied spelling separately. A tree with a handful of nodes may
// contain a large literal, and repeated splices can double that payload.
const MAX_SPELLING: usize = MAX_NODES * 128;

#[derive(Clone, Default)]
pub(super) struct Budget {
    used: usize,
    spelling: usize,
    costs: BTreeMap<String, usize>,
    current: String,
}

impl Budget {
    #[cfg(test)]
    pub fn charged(&self, name: &str) -> usize {
        self.costs.get(name).copied().unwrap_or_default()
    }

    pub fn enter(&mut self, origin: &OriginTrace) {
        let mut names = Vec::new();
        let mut site = origin.as_deref();
        while let Some(frame) = site {
            names.push(frame.name.as_str());
            site = frame.parent.as_deref();
        }
        names.reverse();
        self.current = format!("@{}", names.join(" -> @"));
    }

    pub fn diagnostic(&self, at: usize, reason: impl std::fmt::Display) -> Error {
        let mut message = format!(
            "{reason} on expansion path {} ({}/{MAX_NODES} nodes)",
            self.current, self.used
        );
        if let Some((path, count)) = self.costs.iter().max_by_key(|(_, n)| *n) {
            use std::fmt::Write;
            write!(message, "; most generated nodes: {path} ({count})").unwrap();
        }
        Error::new("E503", at, message)
    }

    pub fn reserve(&mut self, n: usize, at: usize) -> Result<()> {
        if n > MAX_NODES - self.used {
            return Err(self.diagnostic(
                at,
                format_args!("generated syntax exceeds {MAX_NODES} nodes"),
            ));
        }
        self.used += n;
        if let Some(count) = self.costs.get_mut(&self.current) {
            *count += n;
        } else {
            self.costs.insert(self.current.clone(), n);
        }
        Ok(())
    }

    pub fn spelling(&mut self, bytes: usize, at: usize) -> Result<()> {
        if bytes > MAX_SPELLING - self.spelling {
            return Err(self.diagnostic(
                at,
                format_args!("generated spelling exceeds {MAX_SPELLING} bytes"),
            ));
        }
        self.spelling += bytes;
        Ok(())
    }

    pub fn tree(&mut self, root: &Expr, at: usize) -> Result<()> {
        let mut pending = vec![root];
        let mut patterns = Vec::new();
        let mut count = 0;
        while let Some(node) = pending.pop() {
            count += 1;
            match &node.node {
                Node::Lit(s) | Node::Var(s) | Node::Splice(s) | Node::Macro(s, _) => {
                    self.spelling(s.len(), at)?
                }
                Node::Tokens(t) => {
                    count += t.len();
                    for (source, target) in &t.names {
                        self.spelling(source.len() + target.len(), at)?;
                    }
                }
                Node::Lambda(arms) => patterns.extend(arms.iter().flat_map(|arm| &arm.args)),
                Node::Let(p, ..) => patterns.push(p),
                _ => {}
            }
            pending.extend(node.children());
        }
        while let Some(pattern) = patterns.pop() {
            count += 1;
            if let Pat::Tag(s, _) | Pat::Lit(s) | Pat::Bind(s) = pattern {
                self.spelling(s.len(), at)?;
            }
            if let Pat::Tag(_, fields) | Pat::Tuple(fields) = pattern {
                patterns.extend(fields);
            }
        }
        self.reserve(count, at)
    }
}
