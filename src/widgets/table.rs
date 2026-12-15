//! A retained model for virtual tables. Selection and cell identity survive sorting.

use std::{fmt, ops::Range};

use super::{Widgets, row_selection::RowSelection};
mod mutations;
mod ordering;
use crate::node_map::NumericIndex;
pub use ordering::TableOrdering;

pub(super) const MAX_COLUMNS: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RowKey(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ColumnKey(pub u32);

#[derive(Debug, PartialEq, Eq)]
pub struct TableRow {
    pub key: RowKey,
    pub cells: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct TableColumn {
    pub key: ColumnKey,
    pub label: String,
    /// Column dimensions are logical pixels, independent of display scale.
    pub width: u16,
    pub min_width: u16,
    pub max_width: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortDirection {
    Ascending,
    Descending,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableSort {
    pub column: ColumnKey,
    pub direction: SortDirection,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableError {
    InvalidColumnCount,
    InvalidColumn { column: ColumnKey },
    DuplicateRow { row: RowKey },
    InvalidRow { row: RowKey },
    UnknownColumn { column: ColumnKey },
    UnknownRow { row: RowKey },
}

impl fmt::Display for TableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for TableError {}

/// The source rows never change identity. Sorting rebuilds display indices, not
/// payloads, and viewport code only reads the visible range of indices.
pub struct TableModel {
    columns: Vec<TableColumn>,
    rows: Vec<TableRow>,
    by_key: NumericIndex,
    order: Vec<usize>,
    display_indices: Vec<usize>,
    selected: RowSelection,
    sort: Option<TableSort>,
    natural_columns: u32,
    #[cfg(feature = "accessibility")]
    ax_ids: Option<Box<super::virtual_ids::VirtualIds>>,
}

impl TableModel {
    pub fn new(columns: Vec<TableColumn>, rows: Vec<TableRow>) -> Result<Self, TableError> {
        if columns.is_empty() || columns.len() > MAX_COLUMNS {
            return Err(TableError::InvalidColumnCount);
        }
        for (index, column) in columns.iter().enumerate() {
            if columns[..index].iter().any(|other| other.key == column.key)
                || column.min_width == 0
                || column.min_width > column.width
                || column.width > column.max_width
                || Widgets::check_label(&column.label).is_err()
            {
                return Err(TableError::InvalidColumn { column: column.key });
            }
        }
        let by_key = mutations::check_rows(&rows, columns.len())?;
        Ok(Self {
            order: (0..rows.len()).collect(),
            display_indices: (0..rows.len()).collect(),
            columns,
            rows,
            by_key,
            selected: RowSelection::default(),
            sort: None,
            natural_columns: 0,
            #[cfg(feature = "accessibility")]
            ax_ids: None,
        })
    }

    pub fn columns(&self) -> &[TableColumn] {
        &self.columns
    }

    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    pub fn display_index(&self, key: RowKey) -> Option<usize> {
        self.source_index(key).map(|row| self.display_indices[row])
    }

    pub fn visible_rows(
        &self,
        display_range: Range<u64>,
    ) -> impl ExactSizeIterator<Item = &TableRow> {
        self.visible_entries(display_range).map(|(_, row)| row)
    }

    pub(super) fn visible_entries(
        &self,
        display_range: Range<u64>,
    ) -> impl ExactSizeIterator<Item = (usize, &TableRow)> {
        let len = self.order.len() as u64;
        let start = display_range.start.min(len) as usize;
        let end = (display_range.end.min(len) as usize).max(start);
        self.order[start..end]
            .iter()
            .map(|&index| (index, &self.rows[index]))
    }

    pub(super) fn entry_at(&self, display: usize) -> Option<(usize, &TableRow)> {
        let &index = self.order.get(display)?;
        Some((index, &self.rows[index]))
    }

    pub const fn sort(&self) -> Option<TableSort> {
        self.sort
    }

    /// Sort by this column's ordering policy (lexical by default). Equal
    /// cells retain insertion order. `None` restores insertion order.
    pub fn set_sort(&mut self, sort: Option<TableSort>) -> Result<bool, TableError> {
        if self.sort == sort {
            return Ok(false);
        }
        self.apply_sort(sort)?;
        Ok(true)
    }

    fn apply_sort(&mut self, sort: Option<TableSort>) -> Result<(), TableError> {
        if let Some(sort) = sort {
            let column = self.column_index(sort.column)?;
            let rows = &self.rows;
            let natural = self.natural_columns & (1 << column) != 0;
            self.order.sort_unstable_by(|&a, &b| {
                let (a_cell, b_cell) = (&rows[a].cells[column], &rows[b].cells[column]);
                let order = if natural {
                    ordering::natural_cmp(a_cell, b_cell)
                } else {
                    a_cell.cmp(b_cell)
                };
                let order = match sort.direction {
                    SortDirection::Ascending => order,
                    SortDirection::Descending => order.reverse(),
                };
                order.then_with(|| a.cmp(&b))
            });
        } else {
            for (index, row) in self.order.iter_mut().enumerate() {
                *row = index;
            }
        }
        for (display, &source) in self.order.iter().enumerate() {
            self.display_indices[source] = display;
        }
        self.sort = sort;
        Ok(())
    }

    /// Applies a desired logical width, clamped to the declared drag limits.
    pub fn resize_column(&mut self, key: ColumnKey, width: u16) -> Result<bool, TableError> {
        let index = self.column_index(key)?;
        let column = &mut self.columns[index];
        let next = width.clamp(column.min_width, column.max_width);
        let changed = column.width != next;
        column.width = next;
        Ok(changed)
    }

    pub fn set_selected(&mut self, row: RowKey, selected: bool) -> Result<bool, TableError> {
        let index = self
            .source_index(row)
            .ok_or(TableError::UnknownRow { row })?;
        Ok(self.selected.set(index, selected))
    }

    pub fn is_selected(&self, row: RowKey) -> bool {
        self.source_index(row)
            .is_some_and(|index| self.is_source_selected(index))
    }

    pub(super) fn is_source_selected(&self, index: usize) -> bool {
        self.selected.contains(index)
    }

    pub(super) fn select_only(&mut self, index: usize) {
        self.selected.clear();
        self.selected.set(index, true);
    }

    pub(super) fn source_index(&self, key: RowKey) -> Option<usize> {
        self.by_key.get(&key.0).copied()
    }

    fn column_index(&self, key: ColumnKey) -> Result<usize, TableError> {
        self.columns
            .iter()
            .position(|column| column.key == key)
            .ok_or(TableError::UnknownColumn { column: key })
    }
}

#[cfg(test)]
mod tests;
