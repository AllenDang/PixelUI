//! Validate complete row updates before changing table data or identities.

use super::*;

pub(super) fn check_rows(rows: &[TableRow], columns: usize) -> Result<NumericIndex, TableError> {
    let mut by_key = NumericIndex::new();
    for (slot, row) in rows.iter().enumerate() {
        if row.cells.len() != columns
            || row
                .cells
                .iter()
                .any(|text| Widgets::check_label(text).is_err())
        {
            return Err(TableError::InvalidRow { row: row.key });
        }
        if by_key.insert(row.key.0, slot).is_some() {
            return Err(TableError::DuplicateRow { row: row.key });
        }
    }
    Ok(by_key)
}

#[cfg(feature = "accessibility")]
use crate::widgets::virtual_ids::VirtualIds;

impl TableModel {
    pub(in crate::widgets) fn select_key(
        &mut self,
        key: Option<RowKey>,
    ) -> Result<bool, TableError> {
        let slot = key
            .map(|row| self.source_index(row).ok_or(TableError::UnknownRow { row }))
            .transpose()?;
        if self.selected.iter().eq(slot) {
            return Ok(false);
        }
        self.selected.clear();
        if let Some(slot) = slot {
            self.selected.set(slot, true);
        }
        Ok(true)
    }

    /// Replace the row data in new insertion order. Sort, column widths and
    /// selection for surviving keys are retained. Invalid input changes nothing.
    pub fn replace_rows(&mut self, rows: Vec<TableRow>) -> Result<bool, TableError> {
        if self.rows == rows {
            return Ok(false);
        }
        let by_key = check_rows(&rows, self.columns.len())?;
        #[cfg(feature = "accessibility")]
        let ax_ids = VirtualIds::refresh(
            self.ax_ids.as_deref(),
            self.rows.len(),
            rows.iter().map(|row| row.key),
            |key| self.source_index(key),
        );
        let mut selected = RowSelection::default();
        for slot in self.selected.iter() {
            if let Some(&next) = by_key.get(&self.rows[slot].key.0) {
                selected.set(next, true);
            }
        }
        self.rows = rows;
        self.by_key = by_key;
        self.selected = selected;
        self.order.clear();
        self.order.extend(0..self.rows.len());
        self.display_indices.resize(self.rows.len(), 0);
        #[cfg(feature = "accessibility")]
        {
            self.ax_ids = Some(Box::new(ax_ids));
        }
        // Only cells and rows changed. The active sort column is still valid.
        self.apply_sort(self.sort)
            .expect("previously validated sort column");
        Ok(true)
    }

    /// Update one cell by row/column keys, resorting only when it is a sort key.
    pub fn set_cell(
        &mut self,
        row: RowKey,
        column: ColumnKey,
        text: impl Into<String>,
    ) -> Result<bool, TableError> {
        let source = self
            .source_index(row)
            .ok_or(TableError::UnknownRow { row })?;
        let index = self.column_index(column)?;
        let text = text.into();
        Widgets::check_label(&text).map_err(|_| TableError::InvalidRow { row })?;
        if self.rows[source].cells[index] == text {
            return Ok(false);
        }
        self.rows[source].cells[index] = text;
        if self.sort.is_some_and(|sort| sort.column == column) {
            self.apply_sort(self.sort)?;
        }
        Ok(true)
    }

    #[cfg(feature = "accessibility")]
    pub(in crate::widgets) fn ax_row_id(&self, slot: usize) -> Option<u32> {
        VirtualIds::at(self.ax_ids.as_deref(), slot)
    }
}
