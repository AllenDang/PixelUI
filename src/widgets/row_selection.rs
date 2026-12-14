//! Sparse selection flags addressed by immutable source slots, not visual rows.
use crate::node_map::NumericIndex;

#[derive(Default)]
pub(super) struct RowSelection(NumericIndex);

impl RowSelection {
    pub(super) fn contains(&self, slot: usize) -> bool {
        let (page, mask) = position(slot);
        self.0.get(&page).is_some_and(|bits| bits & mask != 0)
    }

    pub(super) fn set(&mut self, slot: usize, selected: bool) -> bool {
        self.update(slot, Some(selected)) != selected
    }

    pub(super) fn toggle(&mut self, slot: usize) -> bool {
        !self.update(slot, None)
    }

    pub(super) fn clear(&mut self) {
        self.0.clear();
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        self.0.iter().flat_map(|(&page, &word)| {
            let base = page as usize * usize::BITS as usize;
            let mut bits = word;
            std::iter::from_fn(move || {
                if bits == 0 {
                    return None;
                }
                let offset = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                Some(base + offset)
            })
        })
    }

    // Return the previous flag. Allocate only nonempty words, even when the
    // highest selected source slot is far from every other selected slot.
    fn update(&mut self, slot: usize, selected: Option<bool>) -> bool {
        let (page, mask) = position(slot);
        if let Some(word) = self.0.get_mut(&page) {
            let was_selected = *word & mask != 0;
            if selected.unwrap_or(!was_selected) {
                *word |= mask;
            } else {
                *word &= !mask;
                if *word == 0 {
                    self.0.remove(&page);
                }
            }
            was_selected
        } else {
            if selected != Some(false) {
                self.0.insert(page, mask);
            }
            false
        }
    }
}

fn position(slot: usize) -> (u64, usize) {
    (
        (slot / usize::BITS as usize) as u64,
        1 << (slot % usize::BITS as usize),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn sparse_words_do_not_alias_at_either_end_of_the_slot_range() {
        let mut selected = RowSelection::default();
        let end_of_first_word = usize::BITS as usize - 1;
        let slots = [0, 1, end_of_first_word, end_of_first_word + 1, usize::MAX];
        for slot in slots.into_iter().rev() {
            assert!(selected.set(slot, true));
            assert!(!selected.set(slot, true));
        }
        assert_eq!(selected.0.len(), 3);
        assert_eq!(selected.iter().collect::<Vec<_>>(), slots);
        assert!(!selected.toggle(usize::MAX));
        assert_eq!(selected.0.len(), 2);
        assert!(!selected.set(usize::MAX, false));
        selected.clear();
        assert_eq!(selected.iter().next(), None);
    }

    #[test]
    fn dense_and_sparse_updates_match_an_ordered_set() {
        let mut selection = RowSelection::default();
        let mut oracle = BTreeSet::new();
        for slot in (0..4096).rev().chain([1 << 20, usize::MAX - 3]) {
            assert_eq!(selection.toggle(slot), oracle.insert(slot));
        }
        for slot in (0..8192).step_by(3).chain([1 << 20, usize::MAX - 3]) {
            assert_eq!(selection.set(slot, false), oracle.remove(&slot));
            assert!(!selection.contains(slot));
        }
        for slot in 0..8192 {
            assert_eq!(selection.contains(slot), oracle.contains(&slot));
        }
        assert!(selection.iter().eq(oracle));
    }
}
