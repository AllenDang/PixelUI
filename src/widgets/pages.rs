//! Page navigation reuses the scene's visibility, focus, clipping and capture state.

use super::WidgetError;
use crate::scene::{NodeId, Scene};

const MAX_PAGES: usize = 128;
const MAX_HISTORY: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PageId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageSpec {
    pub id: PageId,
    pub root: NodeId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageMode {
    Tabs,
    Stack,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageAction {
    Select(PageId),
    Push(PageId),
    Back,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageChange {
    Unchanged,
    Shown { previous: PageId, current: PageId },
}

struct Page {
    root: NodeId,
    focus: Option<NodeId>,
}

/// A single active page in a set of independent, sibling scene subtrees.
/// Combine with `LayoutNode::Layer` to give the pages the same layout area.
/// Without `Widgets::bind_tab_pages`, the deck owns only visibility, not the
/// selection state of a separate manually bound tab group.
pub struct PageDeck {
    // At most MAX_PAGES; flat ordered storage avoids a tree allocation for small decks.
    pages: Vec<(PageId, Page)>,
    active: PageId,
    mode: PageMode,
    history: Vec<PageId>,
}

impl PageDeck {
    /// Takes ownership of the page roots' visibility, leaving their descendants'
    /// own visibility and layout intact. Registers at most 128 sibling roots.
    pub fn new(
        scene: &mut Scene,
        mode: PageMode,
        specs: &[PageSpec],
        initial: PageId,
    ) -> Result<Self, WidgetError> {
        if specs.is_empty() || specs.len() > MAX_PAGES {
            return Err(WidgetError::InvalidPages);
        }
        let mut pages = Vec::<(PageId, Page)>::with_capacity(specs.len());
        let common_parent = scene
            .widget_spec(specs[0].root)
            .ok_or(WidgetError::UnknownNode {
                node: specs[0].root,
            })?
            .parent;
        for spec in specs {
            let node = scene
                .widget_spec(spec.root)
                .ok_or(WidgetError::UnknownNode { node: spec.root })?;
            if node.parent != common_parent || pages.iter().any(|(_, page)| page.root == spec.root)
            {
                return Err(WidgetError::InvalidPages);
            }
            match pages.binary_search_by_key(&spec.id, |entry| entry.0) {
                Ok(_) => return Err(WidgetError::InvalidPages),
                Err(slot) => pages.insert(
                    slot,
                    (
                        spec.id,
                        Page {
                            root: spec.root,
                            focus: None,
                        },
                    ),
                ),
            }
        }
        if pages
            .binary_search_by_key(&initial, |entry| entry.0)
            .is_err()
        {
            return Err(WidgetError::UnknownPage { page: initial });
        }
        for &(id, ref page) in &pages {
            scene.set_visible(page.root, id == initial)?;
        }
        Ok(Self {
            pages,
            active: initial,
            mode,
            history: Vec::new(),
        })
    }

    pub const fn active(&self) -> PageId {
        self.active
    }

    pub fn can_go_back(&self) -> bool {
        !self.history.is_empty()
    }

    pub(super) fn owns_root(&self, root: NodeId) -> bool {
        self.pages.iter().any(|(_, page)| page.root == root)
    }

    pub(super) fn roots(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.pages.iter().map(|(_, page)| page.root)
    }

    pub(super) fn can_show(&self, scene: &Scene, page: PageId) -> bool {
        [self.active, page].into_iter().all(|id| {
            self.page_index(id)
                .is_some_and(|slot| scene.contains_node(self.pages[slot].1.root))
        })
    }

    fn page_index(&self, id: PageId) -> Option<usize> {
        self.pages.binary_search_by_key(&id, |entry| entry.0).ok()
    }

    /// Select a tab or push/pop a navigation stack. A tab switch leaves an external
    /// tab trigger focused; switching from inside the content restores a live
    /// descendant or the first eligible one. Stack actions always attempt page focus.
    pub fn apply(
        &mut self,
        scene: &mut Scene,
        action: PageAction,
    ) -> Result<PageChange, WidgetError> {
        self.apply_filtered(scene, action, |_, _| true)
    }

    pub(super) fn apply_filtered(
        &mut self,
        scene: &mut Scene,
        action: PageAction,
        accepts: impl Fn(&Scene, NodeId) -> bool,
    ) -> Result<PageChange, WidgetError> {
        let current = match (self.mode, action) {
            (PageMode::Tabs, PageAction::Select(page))
            | (PageMode::Stack, PageAction::Push(page)) => page,
            (PageMode::Stack, PageAction::Back) => match self.history.last() {
                Some(&page) => page,
                None => return Ok(PageChange::Unchanged),
            },
            _ => return Err(WidgetError::WrongPageMode),
        };
        let previous = self.active;
        if previous == current {
            return Ok(PageChange::Unchanged);
        }
        if matches!(action, PageAction::Push(_)) && self.history.len() == MAX_HISTORY {
            return Err(WidgetError::FullPageHistory);
        }
        let next = self
            .page_index(current)
            .ok_or(WidgetError::UnknownPage { page: current })?;
        let next_root = self.pages[next].1.root;
        let next_focus = self.pages[next].1.focus;
        let previous_index = self
            .page_index(previous)
            .expect("active page is registered");
        let old = &mut self.pages[previous_index].1;
        for root in [old.root, next_root] {
            if scene.widget_spec(root).is_none() {
                return Err(WidgetError::UnknownNode { node: root });
            }
        }
        let old_focus = scene
            .focus()
            .filter(|&node| scene.in_subtree(old.root, node));
        if old_focus.is_some() {
            old.focus = old_focus;
        }
        scene.set_visible(old.root, false)?;
        scene.set_visible(next_root, true)?;
        if (old_focus.is_some() || self.mode == PageMode::Stack)
            && !next_focus.is_some_and(|node| {
                scene.in_subtree(next_root, node)
                    && accepts(scene, node)
                    && scene.set_focus(Some(node)).is_ok()
            })
        {
            scene.focus_first_in(next_root, accepts);
        }
        match action {
            PageAction::Push(_) => self.history.push(previous),
            PageAction::Back => {
                self.history.pop();
            }
            PageAction::Select(_) => {}
        }
        self.active = current;
        Ok(PageChange::Shown { previous, current })
    }
}

#[cfg(test)]
mod tests;
