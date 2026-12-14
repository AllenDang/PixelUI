//! Dense payload storage with a shared ordered identity index.
use crate::scene::NodeId;
use std::{collections::BTreeMap, ops::Index};

pub(crate) type NumericIndex = BTreeMap<u64, usize>;

// Keep payloads densely packed; the ordered index stores only IDs and slots.
pub(crate) struct NodeMap<V> {
    index: NumericIndex,
    entries: Vec<(NodeId, V)>,
}

impl<V> NodeMap<V> {
    pub(crate) const fn new() -> Self {
        Self {
            index: NumericIndex::new(),
            entries: Vec::new(),
        }
    }

    pub(crate) fn get(&self, key: &NodeId) -> Option<&V> {
        let &slot = self.index.get(&key.storage_key())?;
        Some(&self.entries[slot].1)
    }

    pub(crate) fn get_mut(&mut self, key: &NodeId) -> Option<&mut V> {
        let &slot = self.index.get(&key.storage_key())?;
        Some(&mut self.entries[slot].1)
    }

    #[cfg(feature = "widgets")]
    pub(crate) fn contains_key(&self, key: &NodeId) -> bool {
        self.index.contains_key(&key.storage_key())
    }

    /// Add a fresh identity after the caller has checked uniqueness.
    pub(crate) fn push(&mut self, key: NodeId, payload: V) {
        let key_bits = key.storage_key();
        if let Some(slot) = self.index.insert(key_bits, self.entries.len()) {
            self.index.insert(key_bits, slot);
            panic!("duplicate live node identity");
        }
        self.entries.push((key, payload));
    }

    pub(crate) fn remove(&mut self, key: &NodeId) -> Option<V> {
        let slot = self.index.remove(&key.storage_key())?;
        let (_, value) = self.entries.swap_remove(slot);
        if let Some((moved, _)) = self.entries.get(slot) {
            *self
                .index
                .get_mut(&moved.storage_key())
                .expect("live node identity") = slot;
        }
        Some(value)
    }

    #[cfg(feature = "widgets")]
    pub(crate) fn keys(&self) -> impl Iterator<Item = &NodeId> {
        self.index.values().map(|&slot| &self.entries[slot].0)
    }
}

impl<V> Index<&NodeId> for NodeMap<V> {
    type Output = V;
    fn index(&self, key: &NodeId) -> &Self::Output {
        self.get(key).expect("live node identity")
    }
}
