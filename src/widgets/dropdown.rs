//! A dropdown is a retained button and menu of radio choices, not a second input or paint tree.

use super::{OverlayKind, Widget, WidgetError, Widgets};
use crate::{
    controls::{ControlAction, ControlId, ControlKind, RadioGroup},
    scene::{FocusDirection, NodeId, Scene},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DropdownSpec {
    pub trigger: ControlId,
    pub menu: NodeId,
    pub group: RadioGroup,
    /// Preferred row height in logical pixels; must be nonzero.
    pub row_height: u16,
}

pub(super) struct Dropdown {
    pub(super) spec: DropdownSpec,
    pub(super) rows: Vec<(ControlId, NodeId)>,
    #[cfg(feature = "accessibility")]
    pub(super) name: String,
}

impl Widgets {
    /// Links an existing button to an initially hidden, top-level `OverlayKind::Menu`.
    /// Bind up to 32 immediate radio children in the same group before linking. Their
    /// bounds are owned by the dropdown and laid out in insertion order above or
    /// below its anchor. Do not include the menu or its children in the window layout.
    /// With no enabled options, the trigger is disabled at binding time.
    pub fn bind_dropdown(
        &mut self,
        scene: &mut Scene,
        spec: DropdownSpec,
    ) -> Result<(), WidgetError> {
        let bad = || WidgetError::InvalidDropdown {
            trigger: spec.trigger,
        };
        let trigger = self.control_node(spec.trigger).ok_or_else(bad)?;
        #[cfg(feature = "text-widgets")]
        if self.has_submit_source(scene, trigger) {
            return Err(bad());
        }
        let in_menu = std::iter::successors(Some(trigger), |&node| scene.widget_spec(node)?.parent)
            .any(|node| node == spec.menu);
        if !matches!(self.by_node.get(&trigger), Some(Widget::Control { .. }))
            || !self
                .controls
                .state(spec.trigger)
                .is_some_and(|state| matches!(state.kind, ControlKind::Button(_)))
            || !matches!(
                self.by_node.get(&spec.menu),
                Some(Widget::Overlay(OverlayKind::Menu))
            )
            || in_menu
            || scene.widget_spec(trigger).is_none()
            || spec.row_height == 0
            || self.overlay_layouts.contains_key(&spec.menu)
            || self.command_items.contains_key(&spec.trigger)
            || !scene
                .widget_spec(spec.menu)
                .is_some_and(|node| node.parent.is_none() && !node.visible)
            || self.dropdowns.values().any(|current| {
                current.spec.trigger == spec.trigger
                    || current.spec.menu == spec.menu
                    || current.spec.group == spec.group
            })
        {
            return Err(bad());
        }
        let mut selected = None;
        let mut enabled = false;
        let mut rows = Vec::new();
        for (&(id, state), &node) in self.controls.entries().iter().zip(&self.control_nodes) {
            if let Some((group, is_selected)) = state.kind.choice()
                && group == spec.group
            {
                if !matches!(state.kind, ControlKind::Radio { .. })
                    || !is_child_of(scene, node, spec.menu)
                {
                    return Err(bad());
                }
                if is_selected {
                    selected = Some(node);
                }
                if rows.len() == 32 {
                    return Err(bad());
                }
                // Node IDs follow scene insertion order. Keep the bounded menu
                // ordered as it is built instead of instantiating a general sort.
                let index = rows.partition_point(|&(_, existing)| existing < node);
                rows.insert(index, (id, node));
                enabled |= state.enabled;
            }
        }
        #[cfg(feature = "accessibility")]
        let name = match self.by_node.get(&trigger) {
            Some(Widget::Control { label, .. }) => label.clone(),
            _ => return Err(bad()),
        };
        if let Some(selected) = selected {
            self.reflect_dropdown(scene, trigger, selected)?;
        }
        if !enabled {
            self.controls
                .apply(spec.trigger, ControlAction::SetEnabled(false))?;
            self.sync_control_spec(trigger, spec.trigger);
        }
        self.dropdowns.insert(
            spec.trigger,
            Dropdown {
                spec,
                rows,
                #[cfg(feature = "accessibility")]
                name,
            },
        );
        self.layout_bindings_dirty = true;
        scene.invalidate_content(trigger);
        Ok(())
    }

    pub(super) fn dropdown_activated(
        &mut self,
        scene: &mut Scene,
        id: ControlId,
        node: NodeId,
    ) -> Result<bool, WidgetError> {
        if let Some(dropdown) = self.dropdowns.get(&id) {
            let spec = dropdown.spec;
            if scene.modal_root().is_some_and(|menu| menu != spec.menu) {
                return Err(WidgetError::OverlayBusy);
            }
            if !place(scene, node, dropdown, self.dropdown_scale)? {
                return Ok(false);
            }
            let selected = dropdown.rows.iter().find_map(|&(id, node)| {
                let state = self.controls.state(id)?;
                (state.enabled && state.kind.choice() == Some((spec.group, true))).then_some(node)
            });
            match self.open_overlay(scene, spec.menu) {
                Ok(()) => {}
                Err(WidgetError::Scene(crate::scene::SceneError::NotModalRoot { .. })) => {
                    return Ok(false);
                }
                Err(error) => return Err(error),
            }
            if selected.is_some_and(|node| scene.set_focus(Some(node)).is_ok()) {
                return Ok(true);
            }
            if scene
                .focus()
                .is_none_or(|node| !self.accepts_input_owner(scene, node))
            {
                scene.step_focus_filtered(FocusDirection::Forward, |scene, node| {
                    self.accepts_input_owner(scene, node)
                });
            }
        } else if let Some((group, _)) = self
            .controls
            .state(id)
            .and_then(|state| state.kind.choice())
            && let Some(spec) = self
                .dropdowns
                .values()
                .find_map(|d| (d.spec.group == group).then_some(d.spec))
            && is_child_of(scene, node, spec.menu)
            && let Some(trigger) = self.control_node(spec.trigger)
            && scene.widget_bounds(trigger).is_some()
        {
            self.reflect_dropdown(scene, trigger, node)?;
            if scene.modal_root() == Some(spec.menu) {
                self.close_overlay(scene, spec.menu)?;
            }
        }
        Ok(true)
    }

    pub(crate) fn reflow_dropdown(
        &mut self,
        scene: &mut Scene,
        scale: f64,
    ) -> Result<(), WidgetError> {
        self.dropdown_scale = scale;
        if let Some(menu) = scene.modal_root()
            && let Some(dropdown) = self
                .dropdowns
                .values()
                .find(|picker| picker.spec.menu == menu)
            && let Some(trigger) = self.control_node(dropdown.spec.trigger)
            && !place(scene, trigger, dropdown, scale)?
        {
            self.close_overlay(scene, menu)?;
        }
        Ok(())
    }

    fn reflect_dropdown(
        &mut self,
        scene: &mut Scene,
        trigger: NodeId,
        selected: NodeId,
    ) -> Result<(), WidgetError> {
        if let Some(Widget::Control { label, .. }) = self.by_node.get(&selected) {
            self.set_label(scene, trigger, label.clone())?;
        }
        Ok(())
    }
}

/// Compute against the clipped trigger, not the repaint clip. Move the menu and
/// rows together so a moving parent cannot briefly steal focus from a live row.
fn place(
    scene: &mut Scene,
    trigger: NodeId,
    dropdown: &Dropdown,
    scale: f64,
) -> Result<bool, WidgetError> {
    let Some(anchor) = scene.widget_clip(trigger) else {
        return Ok(false);
    };
    let viewport = scene.widget_viewport();
    let spec = dropdown.spec;
    let rows: Vec<_> = dropdown
        .rows
        .iter()
        .map(|&(_, node)| node)
        .filter(|&node| {
            scene
                .widget_spec(node)
                .is_some_and(|row| row.visible && row.parent == Some(spec.menu))
        })
        .collect();
    let n = rows.len() as i64;
    if n == 0 {
        return Ok(false);
    }
    let desired = super::overlay::physical(u32::from(spec.row_height), scale);
    let Some((top, height)) = super::overlay::vertical_slot(viewport, anchor, desired, n) else {
        return Ok(false);
    };
    let rect = |start, end| crate::scene::RectPx {
        top: (top + start * height) as i32,
        bottom: (top + end * height) as i32,
        ..anchor
    };
    scene.apply_arrangement(
        viewport,
        std::iter::once((spec.menu, rect(0, n))).chain(
            rows.iter()
                .enumerate()
                .map(|(i, &row)| (row, rect(i as i64, i as i64 + 1))),
        ),
    )?;
    Ok(true)
}

fn is_child_of(scene: &Scene, child: NodeId, parent: NodeId) -> bool {
    scene
        .widget_spec(child)
        .is_some_and(|node| node.parent == Some(parent))
}

#[cfg(test)]
mod tests;
