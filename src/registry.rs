//! One registry owns a reference to each live value. The numeric identity
//! never wraps or aliases a later registration, even after removal.
use std::collections::HashMap;

pub(crate) struct Registry<T> {
    last: u64,
    values: HashMap<u64, T>,
}
impl<T> Default for Registry<T> {
    fn default() -> Self {
        Self {
            last: 0,
            values: HashMap::new(),
        }
    }
}
impl<T> Registry<T> {
    pub fn register(&mut self, value: T) -> Option<u64> {
        let id = self.last.checked_add(1)?;
        self.values.try_reserve(1).ok()?;
        self.last = id;
        self.values.insert(id, value);
        Some(id)
    }

    pub fn get(&self, id: u64) -> Option<&T> {
        self.values.get(&id)
    }

    pub fn unregister(&mut self, id: u64) -> Option<T> {
        self.values.remove(&id)
    }
}
