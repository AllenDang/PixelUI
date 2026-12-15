//! Compact identity projection for refreshed virtual AX children. IDs are
//! allocated monotonically per view and retired IDs never name new items.

use super::RowKey;

pub(super) struct VirtualIds {
    ids: Vec<u32>,
    next: u64,
}

impl VirtualIds {
    pub(super) fn at(map: Option<&Self>, slot: usize) -> Option<u32> {
        match map {
            Some(map) => map.ids.get(slot).copied(),
            None => u32::try_from(slot).ok(),
        }
        .filter(|&id| id != u32::MAX)
    }

    pub(super) fn refresh(
        old: Option<&Self>,
        count: usize,
        keys: impl ExactSizeIterator<Item = RowKey>,
        prior_slot: impl Fn(RowKey) -> Option<usize>,
    ) -> Self {
        let mut next = old.map_or(count as u64, |map| map.next);
        let ids = keys
            .map(|key| {
                if let Some(id) = prior_slot(key).and_then(|slot| Self::at(old, slot)) {
                    id
                } else {
                    let id = u32::try_from(next).unwrap_or(u32::MAX);
                    // If the namespace is exhausted, omit those children instead
                    // of aliasing a retired ID. The logical rows remain usable.
                    if id != u32::MAX {
                        next += 1;
                    }
                    id
                }
            })
            .collect();
        Self { ids, next }
    }
}
