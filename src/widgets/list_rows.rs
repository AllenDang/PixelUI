//! Stable source rows and a separate display-order directory for a virtual list.

use crate::node_map::NumericIndex;

use super::{RowIndex, RowKey, WidgetError};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListRowKind {
    Item,
    Section,
    Disabled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListRow {
    pub key: RowKey,
    pub label: String,
    pub kind: ListRowKind,
}

impl ListRow {
    pub fn item(key: RowKey, label: impl Into<String>) -> Self {
        Self {
            key,
            label: label.into(),
            kind: ListRowKind::Item,
        }
    }

    pub fn section(key: RowKey, label: impl Into<String>) -> Self {
        Self {
            key,
            label: label.into(),
            kind: ListRowKind::Section,
        }
    }
}

// The dense arrays hold only live rows. IDs are never recycled on refresh:
// delayed AX actions must not act on a different row occupying a reused slot.
struct StableSources {
    ids: Vec<RowIndex>,
    by_id: NumericIndex,
    next: u64,
}

pub(super) struct ListDirectory {
    by_key: NumericIndex,
    keys: Vec<(RowKey, ListRowKind)>,
    order: Vec<RowIndex>,
    display: Vec<usize>,
    sources: Option<Box<StableSources>>,
}

impl ListDirectory {
    pub(super) fn new(rows: Vec<ListRow>) -> Result<(Self, Vec<String>), WidgetError> {
        let count = rows.len();
        if count > u32::MAX as usize {
            return Err(WidgetError::InvalidList);
        }
        let mut by_key = NumericIndex::new();
        let mut keys = Vec::with_capacity(count);
        let mut labels = Vec::with_capacity(count);
        for (index, row) in rows.into_iter().enumerate() {
            if by_key.insert(row.key.0, index).is_some() {
                return Err(WidgetError::InvalidList);
            }
            keys.push((row.key, row.kind));
            labels.push(row.label);
        }
        Ok((
            Self {
                by_key,
                keys,
                order: (0..count).map(RowIndex).collect(),
                display: (0..count).collect(),
                sources: None,
            },
            labels,
        ))
    }

    pub(super) fn keep_source_ids(&mut self, old: &Self) -> Result<(), WidgetError> {
        let mut next = old
            .sources
            .as_ref()
            .map_or(old.keys.len() as u64, |map| map.next);
        let mut ids = Vec::with_capacity(self.keys.len());
        let mut by_id = NumericIndex::new();
        for (slot, &(key, _)) in self.keys.iter().enumerate() {
            let id = if let Some(id) = old.row_for_key(key) {
                id
            } else {
                let id = u32::try_from(next).map_err(|_| WidgetError::InvalidList)?;
                next += 1;
                RowIndex(id as usize)
            };
            ids.push(id);
            by_id.insert(id.0 as u64, slot);
        }
        self.sources = Some(Box::new(StableSources { ids, by_id, next }));
        Ok(())
    }

    fn id_at(&self, slot: usize) -> RowIndex {
        self.sources
            .as_ref()
            .map_or(RowIndex(slot), |map| map.ids[slot])
    }

    pub(super) fn slot_of(&self, row: RowIndex) -> Option<usize> {
        match &self.sources {
            Some(map) => map.by_id.get(&(row.0 as u64)).copied(),
            None => (row.0 < self.keys.len()).then_some(row.0),
        }
    }

    pub(super) fn row_for_key(&self, key: RowKey) -> Option<RowIndex> {
        self.by_key.get(&key.0).map(|&slot| self.id_at(slot))
    }

    pub(super) fn source_at(&self, display: usize) -> Option<RowIndex> {
        self.order.get(display).map(|slot| self.id_at(slot.0))
    }
    pub(super) fn display_of(&self, row: RowIndex) -> Option<usize> {
        self.slot_of(row).map(|slot| self.display[slot])
    }
    pub(super) fn kind(&self, row: RowIndex) -> Option<ListRowKind> {
        self.slot_of(row).map(|slot| self.keys[slot].1)
    }
    pub(super) fn key(&self, row: RowIndex) -> Option<RowKey> {
        self.slot_of(row).map(|slot| self.keys[slot].0)
    }

    pub(super) fn move_before(
        &mut self,
        row: RowKey,
        before: Option<RowKey>,
    ) -> Result<bool, WidgetError> {
        let source = RowIndex(*self.by_key.get(&row.0).ok_or(WidgetError::InvalidList)?);
        if self.keys[source.0].1 != ListRowKind::Item {
            return Err(WidgetError::InvalidList);
        }
        let old = self.display[source.0];
        let next = match before {
            None => self.order.len(),
            Some(anchor) => {
                let anchor = *self.by_key.get(&anchor.0).ok_or(WidgetError::InvalidList)?;
                self.display[anchor]
            }
        };
        if next == old || next == old + 1 {
            return Ok(false);
        }
        let destination = if next > old { next - 1 } else { next };
        let low = old.min(destination);
        let high = old.max(destination);
        if destination < old {
            self.order[low..=high].rotate_right(1);
        } else {
            self.order[low..=high].rotate_left(1);
        }
        for display_index in low..=high {
            self.display[self.order[display_index].0] = display_index;
        }
        Ok(true)
    }
}
