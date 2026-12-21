//! Placement for retained overlay shells. Content uses ordinary measured layout.

#[cfg(test)]
mod tests;

use super::{OverlayKind, Widget, WidgetError, Widgets, pixel};
use crate::{
    layout::{LogicalSize, MeasuredLayout, Scale},
    node_map::NodeMap,
    scene::{NodeId, RectPx, Scene},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayPlacement {
    /// Fit below the visible anchor or flip above; horizontally clamp to the viewport.
    Anchor(NodeId),
    /// Place a submenu to the side of its button, flipping at window edges.
    Side(NodeId),
    /// Anchor to a secondary click within this node, or to the focused node.
    Context(NodeId),
    Center,
    /// Attach a centered sheet to the top edge of this window's content.
    Sheet,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogOutcome {
    Accepted,
    Cancelled,
    Dismissed,
}

pub(super) struct OverlayLayout {
    pub(super) placement: OverlayPlacement,
    pub(super) layout: MeasuredLayout,
    pub(super) preferred: LogicalSize,
    padding: u32,
}

impl Widgets {
    /// Registers layout for an initially hidden, top-level overlay shell. All
    /// layout nodes must descend from `root`; exclude them from the outer layout.
    pub fn layout_overlay(
        &mut self,
        scene: &Scene,
        root: NodeId,
        placement: OverlayPlacement,
        layout: MeasuredLayout,
    ) -> Result<(), WidgetError> {
        let preferred = layout.preferred();
        self.layout_overlay_sized(scene, root, placement, layout, preferred, 0)
    }

    // A resizable popup can have a larger opening size than its content
    // minimum, keeping fixed controls intact while its viewport shrinks.
    pub(super) fn layout_overlay_sized(
        &mut self,
        scene: &Scene,
        root: NodeId,
        placement: OverlayPlacement,
        layout: MeasuredLayout,
        preferred: LogicalSize,
        padding: u32,
    ) -> Result<(), WidgetError> {
        let bad = || WidgetError::InvalidOverlayLayout { node: root };
        let kind = match self.by_node.get(&root) {
            Some(Widget::Overlay(kind)) => *kind,
            _ => return Err(bad()),
        };
        let placement_ok = match (kind, placement) {
            (OverlayKind::Sheet, OverlayPlacement::Sheet) => true,
            (OverlayKind::Dialog | OverlayKind::Alert, OverlayPlacement::Center) => true,
            (OverlayKind::Popup | OverlayKind::Menu, OverlayPlacement::Anchor(anchor)) => {
                scene.widget_spec(anchor).is_some() && !scene.in_subtree(root, anchor)
            }
            (
                OverlayKind::Menu,
                OverlayPlacement::Side(anchor) | OverlayPlacement::Context(anchor),
            ) => {
                scene.widget_spec(anchor).is_some()
                    && anchor < root
                    && !scene.in_subtree(root, anchor)
            }
            _ => false,
        };
        if !placement_ok
            || scene
                .widget_spec(root)
                .is_none_or(|spec| spec.parent.is_some() || spec.visible)
            || self
                .dropdowns
                .values()
                .any(|dropdown| dropdown.spec.menu == root)
        {
            return Err(bad());
        }
        let leaves = layout
            .arrange(layout.preferred(), Scale::new(1.).expect("unit scale"))
            .map_err(|_| bad())?;
        if leaves
            .iter()
            .any(|leaf| leaf.node == root || !scene.in_subtree(root, leaf.node))
        {
            return Err(bad());
        }
        self.overlay_layouts.insert(
            root,
            OverlayLayout {
                placement,
                layout,
                preferred,
                padding,
            },
        );
        self.layout_bindings_dirty = true;
        Ok(())
    }

    /// Assigns an ordinary child button its dialog outcome. Cancel receives
    /// initial focus when enabled; Escape emits Dismissed, never Accepted.
    pub fn bind_dialog_button(
        &mut self,
        scene: &Scene,
        dialog: NodeId,
        button: NodeId,
        outcome: DialogOutcome,
    ) -> Result<(), WidgetError> {
        let allowed = matches!(
            self.by_node.get(&dialog),
            Some(Widget::Overlay(
                OverlayKind::Dialog | OverlayKind::Alert | OverlayKind::Sheet
            ))
        ) && scene.in_subtree(dialog, button)
            && scene
                .widget_spec(button)
                .is_some_and(|spec| spec.hit_testable && spec.focusable)
            && matches!(self.by_node.get(&button), Some(Widget::Control { id, .. }) if self.state(*id).is_some_and(|state| matches!(state.kind, crate::controls::ControlKind::Button(_))));
        if !allowed
            || outcome == DialogOutcome::Dismissed
            || self.dialog_buttons.contains_key(&button)
            || self
                .dialog_buttons
                .values()
                .any(|pair| *pair == (dialog, outcome))
        {
            return Err(WidgetError::InvalidOverlayLayout { node: dialog });
        }
        self.dialog_buttons.insert(button, (dialog, outcome));
        Ok(())
    }

    pub(super) fn control_message(
        &mut self,
        scene: &mut Scene,
        event: super::WidgetEvent,
    ) -> Result<Option<super::WidgetMessage>, WidgetError> {
        if let Some(&(node, part)) = self.picker_parts.get(&event.node) {
            return self.picker_event(scene, node, part, event.change);
        }
        #[cfg(feature = "text-widgets")]
        if let Some(&(node, part)) = self.select_parts.get(&event.node) {
            return self.select_control(scene, node, part, event.change);
        }
        let editor = self.picker_aliases.get(&event.node).copied();
        if let Some(editor) = editor
            && self.picker_popover(editor).is_some()
        {
            self.picker_trigger_event(scene, event.node, event.change)?;
            return Ok(None);
        }
        if event.change == crate::controls::ControlChange::Activated
            && let Some(source) = self.control_node(event.control)
            && let Some(&(node, outcome)) = self.dialog_buttons.get(&source)
            && scene.modal_root() == Some(node)
        {
            self.close_overlay(scene, node)?;
            return Ok(Some(super::WidgetMessage::DialogResolved { node, outcome }));
        }
        Ok(Some(super::WidgetMessage::Control(event)))
    }

    pub(super) fn dialog_cancel_focus(&self, scene: &mut Scene, root: NodeId) {
        if let Some((&button, _)) = self
            .dialog_buttons
            .iter()
            .find(|(_, resolution)| **resolution == (root, DialogOutcome::Cancelled))
            && self.enabled(button).is_some()
        {
            let _ = scene.set_focus(Some(button));
        }
    }

    pub(super) fn place_overlay(
        &self,
        scene: &mut Scene,
        root: NodeId,
        scale: f64,
    ) -> Result<bool, WidgetError> {
        if let Some(placed) = self.place_toolbar_menu(scene, root, scale)? {
            return Ok(placed);
        }
        if let Some(placed) = self.place_dropdown(scene, root, scale)? {
            return Ok(placed);
        }
        let Some(spec) = self.overlay_layouts.get(&root) else {
            return Ok(true);
        };
        let viewport = scene.widget_viewport();
        let preferred = spec.preferred;
        let width = physical(preferred.width, scale);
        let height = physical(preferred.height, scale);
        let (x, y, w, h) = match spec.placement {
            OverlayPlacement::Anchor(anchor) | OverlayPlacement::Context(anchor) => {
                let Some(anchor) = scene.widget_clip(anchor) else {
                    return Ok(false);
                };
                let anchor = if matches!(spec.placement, OverlayPlacement::Context(_)) {
                    self.menu_point
                        .filter(|&point| anchor.contains(point))
                        .map_or(anchor, |point| RectPx {
                            left: point.x,
                            right: point.x,
                            top: point.y,
                            bottom: point.y,
                        })
                } else {
                    anchor
                };
                let Some(rect) = anchored_rect(viewport, anchor, width, height, 1) else {
                    return Ok(false);
                };
                (
                    i64::from(rect.left),
                    i64::from(rect.top),
                    i64::from(rect.right) - i64::from(rect.left),
                    i64::from(rect.bottom) - i64::from(rect.top),
                )
            }
            OverlayPlacement::Side(anchor) => {
                let Some(anchor) = scene.widget_clip(anchor) else {
                    return Ok(false);
                };
                let (left, top, right, bottom) = (
                    i64::from(viewport.left),
                    i64::from(viewport.top),
                    i64::from(viewport.right),
                    i64::from(viewport.bottom),
                );
                let (w, h) = (width.min(right - left), height.min(bottom - top));
                if w <= 0 || h <= 0 {
                    return Ok(false);
                }
                let (ax, end) = (i64::from(anchor.left), i64::from(anchor.right));
                let x = if end + w <= right || right - end > ax - left {
                    end
                } else {
                    ax - w
                };
                (
                    x.clamp(left, right - w),
                    i64::from(anchor.top).clamp(top, bottom - h),
                    w,
                    h,
                )
            }
            placement => {
                let vw = i64::from(viewport.right) - i64::from(viewport.left);
                let vh = i64::from(viewport.bottom) - i64::from(viewport.top);
                let (w, h) = (width.min(vw), height.min(vh));
                if w <= 0 || h <= 0 {
                    return Ok(false);
                }
                let x = i64::from(viewport.left) + (vw - w) / 2;
                let y = i64::from(viewport.top)
                    + if placement == OverlayPlacement::Sheet {
                        0
                    } else {
                        (vh - h) / 2
                    };
                (x, y, w, h)
            }
        };
        let shell = RectPx {
            left: pixel::edge(x),
            top: pixel::edge(y),
            right: pixel::edge(x + w),
            bottom: pixel::edge(y + h),
        };
        let invalid = || WidgetError::InvalidOverlayLayout { node: root };
        let logical = |extent: i64| ((extent as f64 / scale).floor() as u32).max(1);
        let padding = if spec.padding == 0 {
            0
        } else {
            physical(spec.padding, scale)
                .min((w - 1) / 2)
                .min((h - 1) / 2)
        };
        let layout_scale = Scale::new(scale).map_err(|_| invalid())?;
        let mut leaves = spec
            .layout
            .arrange(
                LogicalSize {
                    width: logical(w - 2 * padding),
                    height: logical(h - 2 * padding),
                },
                layout_scale,
            )
            .map_err(|_| invalid())?;
        leaves.retain(|leaf| scene.contains_node(leaf.node));
        let translate = |r: RectPx| RectPx {
            left: pixel::edge(x + padding + i64::from(r.left)),
            right: pixel::edge(x + padding + i64::from(r.right)),
            top: pixel::edge(y + padding + i64::from(r.top)),
            bottom: pixel::edge(y + padding + i64::from(r.bottom)),
        };
        scene.apply_arrangement(
            viewport,
            std::iter::once((root, shell)).chain(
                leaves
                    .iter()
                    .map(|leaf| (leaf.node, translate(leaf.bounds))),
            ),
        )?;
        Ok(true)
    }

    pub(super) fn placement_scope(&self, scene: &Scene, node: NodeId) -> Option<NodeId> {
        Self::scope_for(&self.by_node, scene, node)
    }

    pub(super) fn scope_for(
        widgets: &NodeMap<Widget>,
        scene: &Scene,
        node: NodeId,
    ) -> Option<NodeId> {
        std::iter::successors(Some(node), |&id| scene.widget_spec(id)?.parent)
            .find(|id| matches!(widgets.get(id), Some(Widget::Overlay(_))))
    }

    // Place a root before the nested viewport and strip writers that depend
    // on its bounds. A child menu then uses the freshly placed trigger.
    pub(super) fn reflow_scope(
        &mut self,
        scene: &mut Scene,
        root: Option<NodeId>,
        scale: f64,
    ) -> Result<bool, WidgetError> {
        if let Some(root) = root
            && !self.place_overlay(scene, root, scale)?
        {
            return Ok(false);
        }
        self.reflow_scroll_and_floating_scope(scene, root, scale)?;
        self.reflow_toolbars(scene, root, scale)?;
        self.reflow_pickers(scene, root, scale)?;
        Ok(true)
    }

    pub(crate) fn reflow_overlays(
        &mut self,
        scene: &mut Scene,
        scale: f64,
    ) -> Result<(), WidgetError> {
        self.dropdown_scale = scale;
        self.retire_picker_popups(scene)?;
        #[cfg(feature = "text-widgets")]
        self.retire_selects(scene)?;
        self.reflow_scope(scene, None, scale)?;
        #[cfg(feature = "text-widgets")]
        self.reflow_combos(scene, scale)?;
        let mut index = 0;
        while let Some(parent) = self.menu_parents.get(index) {
            let root = parent.root;
            if !self.reflow_scope(scene, Some(root), scale)? {
                // Retire the invalid branch and its menus, not just More.
                self.close_overlay(scene, root)?;
                return Ok(());
            }
            // Reflow of a parent's strip can close More and promote that
            // parent to the active modal. It was just placed; don't replay it.
            if scene.modal_root() == Some(root) {
                return Ok(());
            }
            index += 1;
        }
        if let Some(root) = scene.modal_root()
            && !self.reflow_scope(scene, Some(root), scale)?
            && self.dismiss_picker_popup(scene, root, false)?.is_none()
        {
            self.close_overlay(scene, root)?;
        }
        Ok(())
    }
}

pub(super) fn physical(logical: u32, scale: f64) -> i64 {
    (f64::from(logical) * scale)
        .round()
        .clamp(1., f64::from(i32::MAX)) as i64
}

pub(super) fn vertical_slot(
    viewport: RectPx,
    anchor: RectPx,
    desired: i64,
    count: i64,
) -> Option<(i64, i64)> {
    let above = i64::from(anchor.top) - i64::from(viewport.top);
    let below = i64::from(viewport.bottom) - i64::from(anchor.bottom);
    let down = below >= desired * count || below >= above;
    let height = desired.min((if down { below } else { above }) / count);
    if height < desired.min(8) {
        return None;
    }
    let top = if down {
        i64::from(anchor.bottom)
    } else {
        i64::from(anchor.top) - height * count
    };
    Some((top, height))
}

pub(super) fn anchored_rect(
    viewport: RectPx,
    anchor: RectPx,
    width: i64,
    height: i64,
    count: i64,
) -> Option<RectPx> {
    let (y, row) = vertical_slot(viewport, anchor, height, count)?;
    let left = i64::from(viewport.left);
    let right = i64::from(viewport.right);
    let w = width.min(right - left);
    if w <= 0 {
        return None;
    }
    let x = i64::from(anchor.left).clamp(left, right - w);
    Some(RectPx {
        left: pixel::edge(x),
        top: pixel::edge(y),
        right: pixel::edge(x + w),
        bottom: pixel::edge(y + row * count),
    })
}
