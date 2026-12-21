//! View visibility tied to the same control action for pointer, key, AX and code.

use super::*;
use crate::controls::RadioGroup;

impl Widgets {
    /// Couple an already-bound tab group to sibling page roots. Supply each
    /// tab exactly once and select one initially when constructing the controls.
    /// Tabs must be outside all of their pages. This binding owns page-root
    /// visibility; use `PageDeck` directly for app-managed navigation.
    /// No more members can be added to the group after it is bound.
    pub fn bind_tab_pages(
        &mut self,
        scene: &mut Scene,
        group: RadioGroup,
        tabs: &[(ControlId, NodeId)],
    ) -> Result<(), WidgetError> {
        if self.tab_pages.contains_key(&group) {
            return Err(WidgetError::InvalidPages);
        }
        let initial = self
            .controls
            .choice(group)
            .ok_or(WidgetError::InvalidPages)?;
        if self
            .controls
            .entries()
            .iter()
            .filter(|(_, spec)| spec.kind.choice().is_some_and(|(id, _)| id == group))
            .count()
            != tabs.len()
        {
            return Err(WidgetError::InvalidPages);
        }
        let mut pages = Vec::with_capacity(tabs.len());
        for &(id, root) in tabs {
            if !self.controls.state(id).is_some_and(|spec| matches!(spec.kind, ControlKind::Tab { group: actual, .. } if actual == group))
                || self.visibility_owned(root)
            { return Err(WidgetError::InvalidPages); }
            let node = self
                .control_node(id)
                .filter(|&node| scene.contains_node(node))
                .ok_or(WidgetError::InvalidPages)?;
            if tabs.iter().any(|&(_, page)| scene.in_subtree(page, node)) {
                return Err(WidgetError::InvalidPages);
            }
            pages.push(PageSpec {
                id: PageId(id.0),
                root,
            });
        }
        let deck = PageDeck::new(scene, PageMode::Tabs, &pages, PageId(initial.0))?;
        self.tab_pages.insert(group, deck);
        Ok(())
    }

    /// Have a disclosure own one content node's visibility. Its current state
    /// is applied immediately. The content cannot contain its own trigger.
    pub fn bind_disclosure_content(
        &mut self,
        scene: &mut Scene,
        id: ControlId,
        content: NodeId,
    ) -> Result<(), WidgetError> {
        let invalid = || WidgetError::InvalidCommand { id };
        let Some(ControlKind::Disclosure { expanded }) = self.state(id).map(|state| state.kind)
        else {
            return Err(invalid());
        };
        let node = self
            .control_node(id)
            .filter(|&node| scene.contains_node(node))
            .ok_or_else(invalid)?;
        if self.visibility_owned(content)
            || self.disclosures.contains_key(&id)
            || scene.in_subtree(content, node)
        {
            return Err(invalid());
        }
        scene.set_visible(content, expanded)?;
        self.disclosures.insert(
            id,
            components::disclosure::DisclosureBinding::standalone(content),
        );
        Ok(())
    }

    pub(super) fn visibility_owned(&self, node: NodeId) -> bool {
        #[cfg(feature = "text-widgets")]
        if matches!(self.by_node.get(&node), Some(Widget::List(list)) if list.search.is_some()) {
            return true;
        }
        self.bound_visibility_owns(node)
            || self.toolbar_visibility_owns(node)
            || matches!(
                self.by_node.get(&node),
                Some(Widget::Tooltip { .. } | Widget::Overlay(_))
            )
    }

    pub(super) fn bound_visibility_owns(&self, node: NodeId) -> bool {
        self.tab_pages.values().any(|deck| deck.owns_root(node))
            || self
                .disclosures
                .values()
                .any(|binding| binding.content == node)
    }

    pub(super) fn bound_visibility_live(&self, scene: &Scene, id: ControlId) -> bool {
        if let Some(binding) = self.disclosures.get(&id) {
            return scene.contains_node(binding.content);
        }
        if let Some(ControlKind::Tab { group, .. }) = self.state(id).map(|state| state.kind)
            && let Some(deck) = self.tab_pages.get(&group)
        {
            return deck.can_show(scene, PageId(id.0));
        }
        true
    }

    pub(crate) fn verify_visibility_endpoints(&self, scene: &Scene) -> Result<(), WidgetError> {
        for node in self
            .tab_pages
            .values()
            .flat_map(PageDeck::roots)
            .chain(self.disclosures.values().map(|binding| binding.content))
        {
            if !scene.contains_node(node) {
                return Err(WidgetError::UnknownNode { node });
            }
        }
        Ok(())
    }

    pub(super) fn apply_bound_visibility(
        &mut self,
        scene: &mut Scene,
        id: ControlId,
        action: ControlAction,
    ) -> Result<(), WidgetError> {
        let Some(state) = self.state(id).filter(|state| state.enabled) else {
            return Ok(());
        };
        // Validate and change visibility before the matching control action.
        // The enabled Tab/Disclosure activation itself cannot fail afterward.
        match state.kind {
            ControlKind::Disclosure { expanded } => match action {
                ControlAction::Activate => {
                    self.apply_disclosure_visibility(scene, id, !expanded)?
                }
                ControlAction::SetExpanded(value) if expanded != value => {
                    self.apply_disclosure_visibility(scene, id, value)?;
                }
                _ => {}
            },
            ControlKind::Tab {
                group,
                selected: false,
            } if action == ControlAction::Activate => {
                if let Some(mut deck) = self.tab_pages.remove(&group) {
                    let result = deck.apply_filtered(
                        scene,
                        PageAction::Select(PageId(id.0)),
                        |scene, node| self.accepts_input_owner(scene, node),
                    );
                    self.tab_pages.insert(group, deck);
                    result?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
