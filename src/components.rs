//! Iterative Kosaraju decomposition for declaration dependencies. Both
//! type layout and tail-call contracts need the cycles, including self loops.
use std::collections::{BTreeMap, BTreeSet};

type Edges<T> = BTreeMap<T, BTreeSet<T>>;
pub(crate) fn cycles<T: Copy + Ord>(edges: &Edges<T>) -> Vec<BTreeSet<T>> {
    let mut incoming = Edges::new();
    for (&source, targets) in edges {
        for &t in targets {
            incoming.entry(t).or_default().insert(source);
        }
    }
    let mut seen = BTreeSet::new();
    let mut finished = Vec::new();
    for &source in edges.keys() {
        let mut stack = vec![(source, false)];
        while let Some((node, exit)) = stack.pop() {
            if exit {
                finished.push(node);
            } else if seen.insert(node) {
                stack.push((node, true));
                if let Some(next) = edges.get(&node) {
                    stack.extend(next.iter().map(|&v| (v, false)));
                }
            }
        }
    }

    let mut groups = vec![];
    for root in finished.into_iter().rev() {
        if !seen.remove(&root) {
            continue;
        }
        let mut stack = vec![root];
        let mut group = BTreeSet::new();
        while let Some(node) = stack.pop() {
            group.insert(node);
            if let Some(next) = incoming.get(&node) {
                stack.extend(next.iter().copied().filter(|n| seen.remove(n)));
            }
        }
        if group.len() > 1 || edges.get(&root).is_some_and(|out| out.contains(&root)) {
            groups.push(group);
        }
    }
    groups
}
