//! Stable source rows and a separate display-order directory for a virtual list.

use crate::node_map::NumericIndex;

use super::{RowIndex, RowKey, WidgetError};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListRowKind {
    Item,
    Section,
}

pub struct ListRow {
    pub key: RowKey,
    pub label: String,
    pub kind: ListRowKind,
}

pub(super) struct ListDirectory {
    by_key: NumericIndex,
    keys: Vec<(RowKey, ListRowKind)>,
    order: Vec<RowIndex>,
    display: Vec<usize>,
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
            },
            labels,
        ))
    }

    pub(super) fn source_at(&self, display: usize) -> Option<RowIndex> {
        self.order.get(display).copied()
    }
    pub(super) fn display_of(&self, row: RowIndex) -> Option<usize> {
        self.display.get(row.0).copied()
    }
    pub(super) fn kind(&self, row: RowIndex) -> Option<ListRowKind> {
        self.keys.get(row.0).map(|(_, kind)| *kind)
    }
    pub(super) fn key(&self, row: RowIndex) -> Option<RowKey> {
        self.keys.get(row.0).map(|(key, _)| *key)
    }

    pub(super) fn move_before(
        &mut self,
        row: RowKey,
        before: Option<RowKey>,
    ) -> Result<bool, WidgetError> {
        let source = RowIndex(*self.by_key.get(&row.0).ok_or(WidgetError::InvalidList)?);
        if self.kind(source) != Some(ListRowKind::Item) {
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
