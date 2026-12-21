//! Checked widget assembly and preflight for retained windows.

use super::*;
use crate::{
    layout::{MeasuredLayout, SplitMetrics, SplitPosition, StripAxis},
    scene::SceneError,
};
use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};

// Callbacks receive Scene and Widgets, not the window's measured layout.
// Remember the outer claims so synchronous writers use the same admission
// check as frame reflow without sharing or cloning arrangement state.
#[derive(Default)]
pub(super) struct OuterWriters {
    leaves: Vec<NodeId>,
    dividers: Vec<(NodeId, StripAxis, SplitPosition, Option<SplitMetrics>)>,
}

pub(super) fn next_registry_id() -> Result<u64, WidgetError> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
        .map_err(|_| SceneError::IdsExhausted.into())
}

/// A retained command reference scoped to its widget registry and scene node.
/// Unlike a numeric `ControlId`, it cannot silently resolve in another window
/// or in a replacement registry over the same nodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ControlHandle {
    registry: u64,
    node: NodeId,
    id: ControlId,
}

impl Widgets {
    /// Resolve a window-local key to a handle for its live source control.
    pub fn control_handle(&self, scene: &Scene, id: ControlId) -> Option<ControlHandle> {
        let node = self
            .control_node(id)
            .filter(|&node| scene.contains_node(node))?;
        Some(ControlHandle {
            registry: self.registry_id,
            node,
            id,
        })
    }

    /// Like [`Self::perform`], but rejects wrong-window or retired handles
    /// even if the numeric key has a different valid meaning here.
    pub fn perform_handle(
        &mut self,
        scene: &mut Scene,
        handle: ControlHandle,
        action: ControlAction,
    ) -> Result<WidgetEvent, WidgetError> {
        if self.control_handle(scene, handle.id) != Some(handle) {
            return Err(WidgetError::UnknownNode { node: handle.node });
        }
        self.perform(scene, handle.id, action)
    }

    /// Bind an ordinary widget, checking pointer and keyboard eligibility for
    /// interactive roles. Hidden nodes and empty pre-layout bounds are legal.
    /// Use [`Self::bind`] for deliberate pointer-only or keyboard-only views.
    pub fn bind_managed(
        &mut self,
        scene: &Scene,
        node: NodeId,
        widget: Widget,
    ) -> Result<(), WidgetError> {
        let spec = scene
            .widget_spec(node)
            .ok_or(WidgetError::UnknownNode { node })?;
        if interactive(&widget) {
            if !spec.focusable {
                return Err(SceneError::NotFocusable { node }.into());
            }
            if !spec.hit_testable {
                return Err(SceneError::NotCapturable { node }.into());
            }
        }
        if let Widget::Table(table) = &widget {
            table
                .validate_stretch()
                .map_err(|_| WidgetError::InvalidTableGeometry)?;
        }
        self.bind(scene, node, widget)
    }

    /// Move focus to a live bound widget that is eligible for input. Returns
    /// an error without moving focus if the node is disabled, hidden or foreign.
    /// Pass `None` to clear focus, or use `Scene::set_focus` for raw scene nodes.
    pub fn focus_widget(
        &self,
        scene: &mut Scene,
        target: Option<NodeId>,
    ) -> Result<(), WidgetError> {
        if let Some(node) = target {
            if !(self.by_node.contains_key(&node) || self.custom.contains_key(&node))
                || !scene.contains_node(node)
            {
                return Err(WidgetError::UnknownNode { node });
            }
            if !self.accepts_input_owner(scene, node) {
                return Err(SceneError::NotFocusable { node }.into());
            }
        }
        scene.set_focus(target).map_err(WidgetError::Scene)
    }

    pub(crate) fn validate_layout_owners(
        &self,
        scene: &Scene,
        outer: Option<&MeasuredLayout>,
    ) -> Result<(), WidgetError> {
        self.check_layout_owners(scene, outer, false)
    }

    pub(crate) fn layout_bindings_changed(&self) -> bool {
        self.layout_bindings_dirty
    }

    pub(crate) fn attach_layout(&mut self, outer: Option<&MeasuredLayout>) {
        self.outer_writers = outer.map_or_else(OuterWriters::default, |layout| OuterWriters {
            leaves: layout.leaf_nodes().collect(),
            dividers: layout
                .split_dividers()
                .map(|(node, axis, watch)| {
                    (
                        node,
                        axis,
                        watch.position().clone(),
                        watch.metrics.get().cloned(),
                    )
                })
                .collect(),
        });
        self.layout_bindings_dirty = false;
    }

    pub(super) fn admit_layout_write(&self, scene: &Scene) -> Result<(), WidgetError> {
        if self.layout_bindings_dirty {
            self.check_layout_owners(scene, None, true)?;
        }
        Ok(())
    }

    pub(crate) fn verify_runtime_layout(&mut self, scene: &Scene) -> Result<(), WidgetError> {
        self.admit_layout_write(scene)?;
        self.layout_bindings_dirty = false;
        Ok(())
    }

    fn check_layout_owners(
        &self,
        scene: &Scene,
        outer: Option<&MeasuredLayout>,
        allow_retired: bool,
    ) -> Result<(), WidgetError> {
        let mut owned = HashSet::new();
        let mut paired_dividers = HashSet::new();
        if let Some(layout) = outer {
            self.claim_layout(layout, &mut owned, &mut paired_dividers)?;
        } else if allow_retired {
            self.claim_nodes(&mut owned, self.outer_writers.leaves.iter().copied())?;
            for (node, axis, position, metrics) in &self.outer_writers.dividers {
                self.claim_divider(
                    &mut paired_dividers,
                    *node,
                    *axis,
                    position,
                    metrics.as_ref(),
                )?;
            }
        }
        for &node in &self.scroll_areas {
            let Some(Widget::ScrollArea(area)) = self.by_node.get(&node) else {
                continue;
            };
            let clip = area.clip_node();
            if allow_retired && (!scene.contains_node(node) || !scene.contains_node(clip)) {
                continue;
            }
            if scene
                .widget_spec(clip)
                .is_none_or(|spec| spec.parent != Some(node))
                || area.layout().leaf_nodes().any(|leaf| {
                    (!allow_retired || scene.contains_node(leaf))
                        && (leaf == clip || !scene.in_subtree(clip, leaf))
                })
            {
                return Err(WidgetError::InvalidScrollArea { node });
            }
            if !owned.insert(clip) {
                return Err(WidgetError::DuplicateNode { node: clip });
            }
            self.claim_layout(area.layout(), &mut owned, &mut paired_dividers)?;
        }
        for (nodes, layout) in self.floating_layouts(scene) {
            self.claim_nodes(
                &mut owned,
                nodes.filter(|&node| !allow_retired || scene.contains_node(node)),
            )?;
            if let Some(layout) = layout {
                self.claim_layout(layout, &mut owned, &mut paired_dividers)?;
            }
        }
        for bar in &self.toolbars {
            self.claim_nodes(
                &mut owned,
                [bar.menu, bar.spec.more].into_iter().chain(
                    bar.spec
                        .items
                        .iter()
                        .flat_map(|item| [item.button, item.overflow]),
                ),
            )?;
        }
        for (&root, spec) in self.overlay_layouts.iter() {
            // More's explicit strip and menu writers replace its placeholder layout.
            if !self.toolbars.iter().any(|bar| bar.menu == root) {
                self.claim_nodes(&mut owned, [root])?;
                self.claim_layout(&spec.layout, &mut owned, &mut paired_dividers)?;
            }
        }
        for dropdown in self.dropdowns.values() {
            self.claim_nodes(
                &mut owned,
                [dropdown.spec.menu]
                    .into_iter()
                    .chain(dropdown.rows.iter().map(|&(_, row)| row)),
            )?;
        }
        self.claim_nodes(&mut owned, self.tooltips.values().map(|spec| spec.tip))?;
        for picker in self.pickers.values() {
            self.claim_nodes(&mut owned, picker.leaves())?;
        }
        for &node in self.by_node.keys() {
            if allow_retired && !scene.contains_node(node) {
                continue;
            }
            if matches!(self.by_node.get(&node), Some(Widget::Splitter(split)) if split.divider.is_some())
                && !paired_dividers.contains(&node)
            {
                return Err(WidgetError::InvalidSplitter { node });
            }
        }
        Ok(())
    }

    fn claim_nodes(
        &self,
        owned: &mut HashSet<NodeId>,
        nodes: impl IntoIterator<Item = NodeId>,
    ) -> Result<(), WidgetError> {
        for node in nodes {
            if !owned.insert(node) {
                return Err(WidgetError::DuplicateNode { node });
            }
        }
        Ok(())
    }

    fn claim_layout(
        &self,
        layout: &MeasuredLayout,
        owned: &mut HashSet<NodeId>,
        paired_dividers: &mut HashSet<NodeId>,
    ) -> Result<(), WidgetError> {
        self.claim_nodes(owned, layout.leaf_nodes())?;
        for (node, axis, watch) in layout.split_dividers() {
            self.claim_divider(
                paired_dividers,
                node,
                axis,
                watch.position(),
                watch.metrics.get(),
            )?;
        }
        Ok(())
    }

    fn claim_divider(
        &self,
        paired_dividers: &mut HashSet<NodeId>,
        node: NodeId,
        axis: StripAxis,
        position: &SplitPosition,
        metrics: Option<&SplitMetrics>,
    ) -> Result<(), WidgetError> {
        if let Some(Widget::Splitter(splitter)) = self.by_node.get(&node) {
            if splitter.axis != axis
                || !splitter.position.same(position)
                || splitter
                    .metrics
                    .as_ref()
                    .is_some_and(|given| !metrics.is_some_and(|actual| given.same(actual)))
            {
                return Err(WidgetError::InvalidSplitter { node });
            }
            if splitter.divider.is_some() {
                paired_dividers.insert(node);
            }
        }
        Ok(())
    }
}

fn interactive(widget: &Widget) -> bool {
    match widget {
        Widget::Control { .. }
        | Widget::CommandItem { .. }
        | Widget::List(_)
        | Widget::Table(_)
        | Widget::Outline(_)
        | Widget::VirtualGrid(_)
        | Widget::PixelCanvas(_)
        | Widget::Splitter(_)
        | Widget::ScrollArea(_) => true,
        #[cfg(feature = "text-widgets")]
        Widget::TextField(_) => true,
        _ => false,
    }
}
