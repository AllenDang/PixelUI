//! Checked updates for width-adaptive keyed grids.

use super::*;
#[cfg(feature = "accessibility")]
use crate::widgets::virtual_ids::VirtualIds;
use crate::{
    scene::Scene,
    widgets::{Widget, Widgets},
};

pub(super) fn check_items(items: &[GridItem]) -> Result<NumericIndex, WidgetError> {
    if items.len() > u32::MAX as usize {
        return Err(WidgetError::InvalidGrid);
    }
    let mut keys = NumericIndex::new();
    for (index, item) in items.iter().enumerate() {
        Widgets::check_label(&item.label)?;
        if keys.insert(item.key.0, index).is_some() {
            return Err(WidgetError::InvalidGrid);
        }
    }
    Ok(keys)
}

impl VirtualGrid {
    #[cfg(feature = "accessibility")]
    pub(in crate::widgets) fn ax_row_id(&self, slot: usize) -> Option<u32> {
        VirtualIds::at(self.ax_ids.as_deref(), slot)
    }
}

impl Widgets {
    pub fn grid_selection(&self, node: NodeId) -> Option<RowKey> {
        match self.by_node.get(&node)? {
            Widget::VirtualGrid(grid) => grid.selected(),
            _ => None,
        }
    }

    /// Replace tiles without losing a surviving selection or reassigning
    /// retired accessible identities. Duplicate keys and invalid labels do
    /// not change the grid. No callback is replayed.
    pub fn replace_grid_items(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        items: Vec<GridItem>,
    ) -> Result<bool, WidgetError> {
        let bounds = scene
            .widget_bounds(node)
            .ok_or(WidgetError::UnknownNode { node })?;
        let Some(Widget::VirtualGrid(grid)) = self.by_node.get_mut(&node) else {
            return Err(WidgetError::InvalidGrid);
        };
        if grid.items == items {
            return Ok(false);
        }
        let keys = check_items(&items)?;
        #[cfg(feature = "accessibility")]
        {
            let mut prior = NumericIndex::new();
            for (slot, item) in grid.items.iter().enumerate() {
                prior.insert(item.key.0, slot);
            }
            grid.ax_ids = Some(Box::new(VirtualIds::refresh(
                grid.ax_ids.as_deref(),
                grid.items.len(),
                items.iter().map(|item| item.key),
                |key| prior.get(&key.0).copied(),
            )));
        }
        let next = grid.selected().and_then(|key| keys.get(&key.0).copied());
        grid.items = items;
        grid.selected = next;
        let geometry = grid.geometry(bounds, self.dropdown_scale);
        grid.scroll.scroll(geometry.size, 0, 0);
        if let Some(slot) = next {
            grid.select(node, geometry, slot);
        }
        scene.invalidate_content(node);
        Ok(true)
    }

    /// Select a live key or clear selection with `None`, without emitting
    /// `GridSelected`. An unknown key leaves the grid unchanged.
    pub fn set_grid_selection(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        key: Option<RowKey>,
    ) -> Result<bool, WidgetError> {
        let bounds = scene
            .widget_bounds(node)
            .ok_or(WidgetError::UnknownNode { node })?;
        let Some(Widget::VirtualGrid(grid)) = self.by_node.get_mut(&node) else {
            return Err(WidgetError::InvalidGrid);
        };
        let changed = if let Some(key) = key {
            let slot = grid
                .items
                .iter()
                .position(|item| item.key == key)
                .ok_or(WidgetError::InvalidGrid)?;
            let geometry = grid.geometry(bounds, self.dropdown_scale);
            grid.select(node, geometry, slot).0
        } else {
            grid.selected.take().is_some()
        };
        if changed {
            scene.invalidate_content(node);
        }
        Ok(changed)
    }
}
