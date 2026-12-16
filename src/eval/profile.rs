//! Per-invocation accounting. Each evaluation step belongs exclusively
//! to the innermost named function. Self tail calls reuse their frame.
use super::*;

#[derive(Default)]
pub(super) struct Profile {
    path: Vec<String>,
    costs: BTreeMap<Vec<String>, usize>,
    last: usize,
}

impl Profile {
    fn account(&mut self, remaining: usize) {
        if !self.path.is_empty() {
            let steps = self.last - remaining;
            if let Some(count) = self.costs.get_mut(&self.path) {
                *count += steps;
            } else {
                self.costs.insert(self.path.clone(), steps);
            }
        }
        self.last = remaining;
    }
    pub fn mark(&self) -> usize {
        self.path.len()
    }

    // Keep the entry and current callee of a tail-call chain. A cycle
    // cannot grow the diagnostic path or create an unbounded set of keys.
    pub fn enter(&mut self, base: usize, name: &str, remaining: usize) {
        if self.path.len() > base && self.path.last().is_some_and(|n| n == name) {
            return;
        }
        self.account(remaining);
        self.path.truncate(base + 1);
        if self.path.len() == base || self.path[base] != name {
            self.path.push(name.into());
        }
    }
    pub fn leave(&mut self, base: usize, remaining: usize) {
        self.account(remaining);
        self.path.truncate(base);
    }
    pub fn report(&self, mut err: Error) -> Error {
        if err.code == "E503"
            && let Some((path, cost)) = self.costs.iter().max_by_key(|(_, n)| *n)
        {
            use std::fmt::Write;
            write!(
                err.message,
                "; most evaluation steps: {} ({cost})",
                path.join(" -> ")
            )
            .unwrap();
        }
        err
    }
}
