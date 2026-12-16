//! Shared outline state with stable keys and an iterative visible preorder.

use std::{fmt, ops::Range};

use super::{RowKey, Widgets};
use crate::node_map::NumericIndex;
mod refresh;

#[derive(Debug, PartialEq, Eq)]
pub struct OutlineItem {
    pub key: RowKey,
    pub parent: Option<RowKey>,
    pub label: String,
    pub expanded: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutlineRow<'a> {
    pub key: RowKey,
    pub depth: u32,
    pub label: &'a str,
    /// `None` identifies a leaf.
    pub expanded: Option<bool>,
    pub selected: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutlineAction {
    Select(RowKey),
    SetExpanded { key: RowKey, expanded: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutlineChange {
    Unchanged,
    Selected(RowKey),
    Expanded {
        key: RowKey,
        expanded: bool,
        selection: Option<RowKey>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutlineError {
    DuplicateKey(RowKey),
    UnknownKey(RowKey),
    HiddenKey(RowKey),
    InvalidLabel(RowKey),
    Cycle,
}

impl fmt::Display for OutlineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for OutlineError {}

pub struct OutlineModel {
    items: Vec<OutlineItem>,
    by_key: NumericIndex,
    forest: Forest,
    visible: Vec<(usize, u32)>,
    visible_index: Vec<Option<usize>>,
    selected: Option<RowKey>,
    #[cfg(feature = "accessibility")]
    ax_ids: Option<Box<super::virtual_ids::VirtualIds>>,
}

impl OutlineModel {
    /// Parent entries can appear anywhere in the input. Sibling order is insertion order.
    pub fn new(items: Vec<OutlineItem>) -> Result<Self, OutlineError> {
        let mut by_key = NumericIndex::new();
        for (index, item) in items.iter().enumerate() {
            if Widgets::check_label(&item.label).is_err() {
                return Err(OutlineError::InvalidLabel(item.key));
            }
            if by_key.insert(item.key.0, index).is_some() {
                return Err(OutlineError::DuplicateKey(item.key));
            }
        }
        let forest = Forest::new(&items, &by_key)?;
        if forest.preorder(None).count() != items.len() {
            return Err(OutlineError::Cycle);
        }
        let mut model = Self {
            visible_index: vec![None; items.len()],
            visible: Vec::new(),
            selected: None,
            by_key,
            items,
            forest,
            #[cfg(feature = "accessibility")]
            ax_ids: None,
        };
        model.refresh();
        Ok(model)
    }

    pub fn visible_count(&self) -> usize {
        self.visible.len()
    }

    pub const fn selected(&self) -> Option<RowKey> {
        self.selected
    }

    pub fn parent(&self, key: RowKey) -> Option<RowKey> {
        self.items[self.source_index(key)?].parent
    }

    pub fn visible_index(&self, key: RowKey) -> Option<usize> {
        self.visible_index[self.source_index(key)?]
    }

    fn source_index(&self, key: RowKey) -> Option<usize> {
        self.by_key.get(&key.0).copied()
    }

    #[cfg(feature = "text-widgets")]
    pub(super) fn picker_item(&self, key: RowKey) -> Option<&OutlineItem> {
        self.items.get(self.source_index(key)?)
    }

    #[cfg(feature = "text-widgets")]
    pub(super) fn picker_items(&self) -> &[OutlineItem] {
        &self.items
    }

    #[cfg(feature = "text-widgets")]
    pub(super) fn picker_branch(&self, key: RowKey) -> bool {
        self.source_index(key)
            .is_some_and(|i| self.forest.has_children(i))
    }

    pub fn visible_rows(
        &self,
        display_range: Range<u64>,
    ) -> impl ExactSizeIterator<Item = OutlineRow<'_>> {
        self.visible_entries(display_range).map(|(_, row)| row)
    }

    pub(super) fn visible_entries(
        &self,
        display_range: Range<u64>,
    ) -> impl ExactSizeIterator<Item = (usize, OutlineRow<'_>)> {
        let len = self.visible.len() as u64;
        let start = display_range.start.min(len) as usize;
        let end = (display_range.end.min(len) as usize).max(start);
        self.visible[start..end].iter().map(|&(i, depth)| {
            let item = &self.items[i];
            (
                i,
                OutlineRow {
                    key: item.key,
                    depth,
                    label: &item.label,
                    expanded: self.forest.has_children(i).then_some(item.expanded),
                    selected: self.selected == Some(item.key),
                },
            )
        })
    }

    pub fn apply(&mut self, action: OutlineAction) -> Result<OutlineChange, OutlineError> {
        match action {
            OutlineAction::Select(key) => {
                let i = self.index(key)?;
                if self.visible_index[i].is_none() {
                    return Err(OutlineError::HiddenKey(key));
                }
                if self.selected == Some(key) {
                    return Ok(OutlineChange::Unchanged);
                }
                self.selected = Some(key);
                Ok(OutlineChange::Selected(key))
            }
            OutlineAction::SetExpanded { key, expanded } => {
                let i = self.index(key)?;
                if !self.forest.has_children(i) || self.items[i].expanded == expanded {
                    return Ok(OutlineChange::Unchanged);
                }
                self.items[i].expanded = expanded;
                if self.visible_index[i].is_some() {
                    self.refresh();
                    if self
                        .selected
                        .is_some_and(|row| self.visible_index(row).is_none())
                    {
                        self.selected = Some(key);
                    }
                }
                Ok(OutlineChange::Expanded {
                    key,
                    expanded,
                    selection: self.selected,
                })
            }
        }
    }

    fn index(&self, key: RowKey) -> Result<usize, OutlineError> {
        self.source_index(key).ok_or(OutlineError::UnknownKey(key))
    }

    fn refresh(&mut self) {
        for (i, _) in self.visible.drain(..) {
            self.visible_index[i] = None;
        }
        for (i, depth) in self.forest.preorder(Some(&self.items)) {
            self.visible_index[i] = Some(self.visible.len());
            self.visible.push((i, depth));
        }
    }
}

// A first-child/next-sibling pair per item, plus a virtual root. This
// replaces a heap allocation for every non-leaf parent.
struct Forest(Vec<[usize; 2]>);

impl Forest {
    fn new(items: &[OutlineItem], by_key: &NumericIndex) -> Result<Self, OutlineError> {
        let end = items.len();
        let mut links = vec![[end; 2]; end + 1];
        for (edge, item) in links.iter_mut().zip(items) {
            if let Some(parent) = item.parent {
                edge[1] = *by_key
                    .get(&parent.0)
                    .ok_or(OutlineError::UnknownKey(parent))?;
            }
        }
        // Temporarily store parent slots in the sibling field. Inserting
        // from the end preserves source order without a separate tail array.
        for i in (0..end).rev() {
            let parent = links[i][1];
            let sibling = std::mem::replace(&mut links[parent][0], i);
            links[i][1] = sibling;
        }
        Ok(Self(links))
    }

    fn has_children(&self, item: usize) -> bool {
        self.0[item][0] != self.0.len() - 1
    }

    // Passing no items walks every edge, including collapsed subtrees, to
    // validate that every item is reachable from the virtual root.
    fn preorder<'a>(
        &'a self,
        visible: Option<&'a [OutlineItem]>,
    ) -> impl Iterator<Item = (usize, u32)> + 'a {
        let end = self.0.len() - 1;
        let mut next = (self.0[end][0], 0_u32);
        let mut pending = Vec::new();
        std::iter::from_fn(move || {
            let (item, depth) = if next.0 == end { pending.pop()? } else { next };
            let [child, sibling] = self.0[item];
            next = (sibling, depth);
            if child != end && visible.is_none_or(|items| items[item].expanded) {
                if sibling != end {
                    pending.push(next);
                }
                next = (child, depth.saturating_add(1));
            }
            Some((item, depth))
        })
    }
}

#[cfg(test)]
mod tests;
