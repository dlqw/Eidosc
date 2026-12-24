//! Persistent graph storage. Back edges are indices, never strong pointers.
use std::collections::HashSet;
use std::sync::Arc;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId {
    slot: usize,
    generation: u64,
}
#[derive(Debug, Clone)]
struct Slot<T> {
    generation: u64,
    value: Option<T>,
    edges: Vec<NodeId>,
    index: Option<HashSet<NodeId>>,
}
#[derive(Debug, Clone)]
struct Store<T> {
    slots: Vec<Slot<T>>,
    free: Vec<usize>,
    live: usize,
}
#[derive(Debug, Clone)]
pub struct Graph<T>(Arc<Store<T>>);
impl<T: Clone> Graph<T> {
    pub fn empty() -> Self {
        Self(Arc::new(Store {
            slots: vec![],
            free: vec![],
            live: 0,
        }))
    }
    pub fn insert(mut self, value: T) -> (Self, NodeId) {
        let store = Arc::make_mut(&mut self.0);
        let slot = store.free.pop().unwrap_or_else(|| {
            store.slots.push(Slot {
                generation: 0,
                value: None,
                edges: vec![],
                index: None,
            });
            store.slots.len() - 1
        });
        store.live += 1;
        let node = &mut store.slots[slot];
        node.value = Some(value);
        let generation = node.generation;
        (self, NodeId { slot, generation })
    }
    fn find(&self, id: NodeId) -> Option<&Slot<T>> {
        self.0
            .slots
            .get(id.slot)
            .filter(|node| node.generation == id.generation && node.value.is_some())
    }
    pub fn get(&self, id: NodeId) -> Option<T> {
        self.find(id)?.value.clone()
    }
    pub fn remove(mut self, id: NodeId) -> Self {
        if self.find(id).is_some() {
            let store = Arc::make_mut(&mut self.0);
            store.live -= 1;
            let node = &mut store.slots[id.slot];
            node.value = None;
            node.edges.clear();
            node.index = None;
            if let Some(next) = node.generation.checked_add(1) {
                node.generation = next;
                store.free.push(id.slot)
            }
        }
        self
    }
    pub fn size(&self) -> usize {
        self.0.live
    }
    pub fn nodes(&self) -> Vec<NodeId> {
        self.0
            .slots
            .iter()
            .enumerate()
            .filter_map(|(slot, node)| {
                node.value.as_ref().map(|_| NodeId {
                    slot,
                    generation: node.generation,
                })
            })
            .collect()
    }
    pub fn update(mut self, id: NodeId, value: T) -> Self {
        if self.find(id).is_some() {
            Arc::make_mut(&mut self.0).slots[id.slot].value = Some(value);
        }
        self
    }
    pub fn disconnect(mut self, from: NodeId, to: NodeId) -> Self {
        if self.find(from).is_some() && self.find(to).is_some() {
            let slot = &mut Arc::make_mut(&mut self.0).slots[from.slot];
            slot.edges.retain(|&id| id != to);
            if let Some(index) = &mut slot.index {
                index.remove(&to);
            }
        }
        self
    }
    pub fn connect(mut self, from: NodeId, to: NodeId) -> Self {
        if self.find(from).is_some() && self.find(to).is_some() {
            let slot = &mut Arc::make_mut(&mut self.0).slots[from.slot];
            if slot.index.is_none() && slot.edges.len() >= 8 {
                slot.index = Some(slot.edges.iter().copied().collect());
            }
            let fresh = match &mut slot.index {
                Some(index) => index.insert(to),
                None => !slot.edges.contains(&to),
            };
            if fresh {
                slot.edges.push(to)
            }
        }
        self
    }
    pub fn has_edge(&self, from: NodeId, to: NodeId) -> bool {
        self.find(to).is_some()
            && self.find(from).is_some_and(|slot| match &slot.index {
                Some(index) => index.contains(&to),
                None => slot.edges.contains(&to),
            })
    }
    pub fn edges(&self) -> Vec<(NodeId, NodeId)> {
        let mut result = Vec::new();
        for (slot, node) in self.0.slots.iter().enumerate() {
            if node.value.is_some() {
                let from = NodeId {
                    slot,
                    generation: node.generation,
                };
                for &to in &node.edges {
                    if self.find(to).is_some() {
                        result.push((from, to));
                    }
                }
            }
        }
        result
    }
    pub fn neighbors(&self, id: NodeId) -> Vec<NodeId> {
        self.find(id)
            .into_iter()
            .flat_map(|n| n.edges.iter().copied())
            .filter(|x| self.find(*x).is_some())
            .collect()
    }
}
