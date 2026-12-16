//! Replace a retained outline's forest while keeping surviving user state.

use super::*;
#[cfg(feature = "accessibility")]
use crate::widgets::virtual_ids::VirtualIds;

impl OutlineModel {
    /// Refresh keys, labels and parentage transactionally. A branch present
    /// before and after keeps its expansion state. New branches use the
    /// supplied state. Removed selection clears; surviving selection hidden
    /// by reparenting moves to its nearest visible ancestor in the new tree.
    pub fn replace_items(&mut self, items: Vec<OutlineItem>) -> Result<bool, OutlineError> {
        self.replace_projection(items, true)
    }

    pub(in crate::widgets) fn replace_projection(
        &mut self,
        items: Vec<OutlineItem>,
        preserve_expansion: bool,
    ) -> Result<bool, OutlineError> {
        if self.items == items {
            return Ok(false);
        }
        let mut next = Self::new(items)?;
        let mut visibility_changed = false;
        for (slot, item) in next.items.iter_mut().enumerate() {
            if preserve_expansion
                && let Some(old) = self
                    .source_index(item.key)
                    .filter(|&slot| self.forest.has_children(slot))
                && next.forest.has_children(slot)
            {
                let expanded = self.items[old].expanded;
                visibility_changed |= expanded != item.expanded;
                item.expanded = expanded;
            }
        }
        if self.items == next.items {
            return Ok(false);
        }
        if visibility_changed {
            next.refresh();
        }
        let mut selected = self
            .selected
            .filter(|&key| next.source_index(key).is_some());
        while let Some(key) = selected {
            if next.visible_index(key).is_some() {
                break;
            }
            selected = next.parent(key);
        }
        next.selected = selected;
        #[cfg(feature = "accessibility")]
        {
            next.ax_ids = Some(Box::new(VirtualIds::refresh(
                self.ax_ids.as_deref(),
                self.items.len(),
                next.items.iter().map(|item| item.key),
                |key| self.source_index(key),
            )));
        }
        *self = next;
        Ok(true)
    }

    #[cfg(feature = "accessibility")]
    pub(in crate::widgets) fn ax_row_id(&self, slot: usize) -> Option<u32> {
        VirtualIds::at(self.ax_ids.as_deref(), slot)
    }
}
