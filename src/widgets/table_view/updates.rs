//! Public, synchronous mutations of an already-bound table.

use super::*;
use crate::{
    scene::Scene,
    widgets::{TableError, TableRow, Widget, Widgets},
};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableUpdateError {
    UnknownNode { node: NodeId },
    NotTable { node: NodeId },
    Data(TableError),
}

impl fmt::Display for TableUpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for TableUpdateError {}

impl Widgets {
    /// Read the bound model, including current selection, widths and sort.
    pub fn table_model(&self, node: NodeId) -> Option<&TableModel> {
        match self.by_node.get(&node)? {
            Widget::Table(view) => Some(view.model()),
            _ => None,
        }
    }

    /// Replace rows without rebinding the table or replaying input events.
    /// Keeps the user-adjusted widths, sort and surviving selection/AX identity.
    pub fn replace_table_rows(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        rows: Vec<TableRow>,
    ) -> Result<bool, TableUpdateError> {
        self.update_table(scene, node, false, |view| view.model.replace_rows(rows))
    }

    /// Edit one cell without rebinding. The active ordering is reapplied if
    /// this cell belongs to the sort column. No user event is queued.
    pub fn set_table_cell(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        row: RowKey,
        column: ColumnKey,
        text: impl Into<String>,
    ) -> Result<bool, TableUpdateError> {
        self.update_table(scene, node, false, |view| {
            view.model.set_cell(row, column, text)
        })
    }

    /// Change the bound table's sort with the same policy as its header.
    pub fn set_table_sort(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        sort: Option<TableSort>,
    ) -> Result<bool, TableUpdateError> {
        self.update_table(scene, node, false, |view| view.model.set_sort(sort))
    }

    /// Set the logical width, clamped to the column limits. Fixes a stretched
    /// column to that width. Does not queue a user resize event.
    pub fn set_table_column_width(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        column: ColumnKey,
        width: u16,
    ) -> Result<bool, TableUpdateError> {
        self.update_table(scene, node, true, |view| {
            let changed = view.model.resize_column(column, width)?;
            if view.stretch == Some(column) {
                view.stretch = None;
                Ok(true)
            } else {
                Ok(changed)
            }
        })
    }

    /// Set or clear the interactive table's single selection without replaying
    /// `TableSelected`. The standalone model separately supports multiple flags.
    pub fn set_table_selection(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        key: Option<RowKey>,
    ) -> Result<bool, TableUpdateError> {
        self.update_table(scene, node, false, |view| {
            let changed = view.model.select_key(key)? || view.cursor != key;
            view.cursor = key;
            Ok(changed)
        })
    }

    fn update_table(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        column_width_changed: bool,
        change: impl FnOnce(&mut TableView) -> Result<bool, TableError>,
    ) -> Result<bool, TableUpdateError> {
        let bounds = scene
            .widget_bounds(node)
            .ok_or(TableUpdateError::UnknownNode { node })?;
        let Some(Widget::Table(view)) = self.by_node.get_mut(&node) else {
            return Err(TableUpdateError::NotTable { node });
        };
        let prior = match view.header_press {
            Some(HeaderPress::Resize { .. } | HeaderPress::Scroll(_)) => {
                let geometry = view.geometry(bounds, self.dropdown_scale);
                let offset = view.scroll.offset(geometry.size);
                Some((geometry, offset))
            }
            _ => None,
        };
        if !change(view).map_err(TableUpdateError::Data)? {
            return Ok(false);
        }
        view.keyboard_sort = None;
        let geometry = view.geometry(bounds, self.dropdown_scale);
        view.scroll.scroll(geometry.size, 0, 0);
        if let Some(key) = view.cursor {
            if let Some(display) = view.model.display_index(key) {
                view.reveal(&geometry, display);
            } else {
                view.cursor = None;
            }
        }
        // Updating a row is not by itself a geometry change. Keep the live
        // resize while the header and its horizontal offset are unchanged.
        let invalidate_press = match view.header_press {
            Some(HeaderPress::Sort(_)) => true,
            Some(HeaderPress::Resize { .. }) => {
                column_width_changed
                    || prior.is_some_and(|(old, offset)| {
                        old.header != geometry.header
                            || old.edges != geometry.edges
                            || offset.x != view.scroll.offset(geometry.size).x
                    })
            }
            Some(HeaderPress::Scroll(_)) => prior.is_some_and(|(old, offset)| {
                old.size != geometry.size || offset != view.scroll.offset(geometry.size)
            }),
            None => false,
        };
        if invalidate_press {
            view.header_press = None;
        }
        scene.invalidate_content(node);
        Ok(true)
    }
}
