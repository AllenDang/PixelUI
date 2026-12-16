//! Sorted storage for sparse widget bindings, separate from the retained main maps.
//!
//! These registrations are predominantly constructed in node order. Keys stay
//! contiguous for binary search; one search per key type is shared by every
//! metadata value type. Iteration keeps the same deterministic key order as
//! the retained maps.

pub(super) struct Metadata<K, V> {
    keys: Vec<K>,
    values: Vec<V>,
}

impl<K: Ord, V> Default for Metadata<K, V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: Ord, V> Metadata<K, V> {
    pub(super) const fn new() -> Self {
        Self {
            keys: Vec::new(),
            values: Vec::new(),
        }
    }

    pub(super) fn get(&self, key: &K) -> Option<&V> {
        Some(&self.values[find(&self.keys, key).ok()?])
    }

    pub(super) fn get_mut(&mut self, key: &K) -> Option<&mut V> {
        Some(&mut self.values[find(&self.keys, key).ok()?])
    }

    pub(super) fn contains_key(&self, key: &K) -> bool {
        find(&self.keys, key).is_ok()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    pub(super) fn insert(&mut self, key: K, value: V) {
        match self.insertion(&key) {
            Ok(index) => self.values[index] = value,
            Err(index) => {
                self.values.insert(index, value);
                self.keys.insert(index, key);
            }
        }
    }

    pub(super) fn get_or_insert_default(&mut self, key: K) -> &mut V
    where
        V: Default,
    {
        let index = match self.insertion(&key) {
            Ok(index) => index,
            Err(index) => {
                self.values.insert(index, V::default());
                self.keys.insert(index, key);
                index
            }
        };
        &mut self.values[index]
    }

    pub(super) fn remove(&mut self, key: &K) -> Option<V> {
        let index = find(&self.keys, key).ok()?;
        self.keys.remove(index);
        Some(self.values.remove(index))
    }

    pub(super) fn values(&self) -> std::slice::Iter<'_, V> {
        self.values.iter()
    }

    pub(super) fn iter(&self) -> std::iter::Zip<std::slice::Iter<'_, K>, std::slice::Iter<'_, V>> {
        self.keys.iter().zip(&self.values)
    }

    pub(super) fn iter_mut(
        &mut self,
    ) -> std::iter::Zip<std::slice::Iter<'_, K>, std::slice::IterMut<'_, V>> {
        self.keys.iter().zip(&mut self.values)
    }

    fn insertion(&self, key: &K) -> Result<usize, usize> {
        if self.keys.last().is_none_or(|last| last < key) {
            Err(self.keys.len())
        } else {
            find(&self.keys, key)
        }
    }
}

fn find<K: Ord>(keys: &[K], key: &K) -> Result<usize, usize> {
    keys.binary_search(key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn unordered_registrations_replace_remove_and_iterate_like_the_retained_maps() {
        let mut map = Metadata::new();
        let mut oracle = BTreeMap::new();
        for step in 0..10_000 {
            let key = step * 3571 % 10_000;
            map.insert(key, key.to_string());
            oracle.insert(key, key.to_string());
        }
        for key in 0..10_000 {
            if key % 5 == 0 {
                assert_eq!(map.remove(&key), oracle.remove(&key));
            } else if key % 7 == 0 {
                map.insert(key, "updated".to_string());
                oracle.insert(key, "updated".to_string());
            }
            assert_eq!(map.get(&key), oracle.get(&key));
        }
        assert!(map.iter().eq(oracle.iter()));
    }
}
