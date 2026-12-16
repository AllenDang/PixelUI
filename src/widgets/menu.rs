//! Command menus reuse retained controls and the scene's single modal focus owner.

use super::{OverlayKind, OverlayPlacement, Widget, WidgetError, Widgets};
use crate::{
    controls::{ControlId, ControlKind},
    input::{Input, Key, Phase, PointerButton, Shortcut},
    scene::{FocusDirection, NodeId, PointPx, Scene},
};

#[derive(Clone, Copy)]
pub(super) struct MenuParent {
    pub(super) root: NodeId,
    pub(super) trigger: NodeId,
}

impl Widgets {
    /// Bind an application command to a unique window-local chord. Native
    /// editing, text shortcuts and active composition take priority.
    pub fn bind_shortcut(&mut self, id: ControlId, shortcut: Shortcut) -> Result<(), WidgetError> {
        if !self.is_shortcut_command(id)
            || self.shortcuts.contains_key(&shortcut)
            || self.shortcuts.values().any(|&bound| bound == id)
        {
            return Err(WidgetError::InvalidCommand { id });
        }
        self.shortcuts.insert(shortcut, id);
        Ok(())
    }

    /// The command's currently registered window-local shortcut, if any.
    pub fn command_shortcut(&self, id: ControlId) -> Option<Shortcut> {
        self.shortcuts
            .iter()
            .find_map(|(&shortcut, &bound)| (bound == id).then_some(shortcut))
    }

    pub(super) fn is_shortcut_command(&self, id: ControlId) -> bool {
        !self.dropdowns.contains_key(&id)
            && self.state(id).is_some_and(|state| {
                matches!(
                    state.kind,
                    ControlKind::Button(_)
                        | ControlKind::Check { .. }
                        | ControlKind::Toggle { .. }
                        | ControlKind::Radio { .. }
                )
            })
    }

    pub(super) fn shortcut_event(
        &mut self,
        scene: &mut Scene,
        shortcut: Shortcut,
    ) -> Result<Option<super::WidgetEvent>, WidgetError> {
        let Some(&id) = self.shortcuts.get(&shortcut) else {
            return Ok(None);
        };
        let scope = scene.modal_root();
        let visible = |node| {
            scene.widget_clip(node).is_some()
                && scope.is_none_or(|root| scene.in_subtree(root, node))
        };
        let node = self
            .control_node(id)
            .into_iter()
            .chain(self.command_items.get(&id).into_iter().flatten().copied())
            .find(|&node| visible(node));
        let node = node.or_else(|| {
            self.control_node(id)
                .filter(|&source| self.toolbar_overflow_command(scene, source))
        });
        if let Some(node) = node {
            self.activate(scene, node)
        } else {
            Ok(None)
        }
    }

    pub(super) fn open_context_menu(
        &mut self,
        scene: &mut Scene,
        menu: NodeId,
        point: Option<PointPx>,
    ) -> Result<(), WidgetError> {
        self.menu_point = point;
        let result = self.open_overlay(scene, menu);
        if scene.modal_root() != Some(menu) {
            self.menu_point = None;
        }
        result
    }

    /// Routes a button's ordinary activation (including AX Click) to its menu.
    /// For a submenu, declare `OverlayPlacement::Side(button)`; the button must
    /// be a child of an older menu root. Insert submenu roots in paint order.
    pub fn bind_menu_button(
        &mut self,
        scene: &Scene,
        button: NodeId,
        menu: NodeId,
    ) -> Result<(), WidgetError> {
        let bad = || WidgetError::InvalidOverlayLayout { node: menu };
        let placement = self.overlay_layouts.get(&menu).ok_or_else(bad)?.placement;
        let Some((id, _, _)) = self.control_parts(button) else {
            return Err(bad());
        };
        let Some(spec) = scene.widget_spec(button) else {
            return Err(bad());
        };
        #[cfg(feature = "text-widgets")]
        if self.has_submit_source(scene, button) {
            return Err(bad());
        }
        if !matches!(
            self.by_node.get(&menu),
            Some(Widget::Overlay(OverlayKind::Menu))
        ) || !matches!(self.by_node.get(&button), Some(Widget::Control { .. }))
            || !self
                .state(id)
                .is_some_and(|state| matches!(state.kind, ControlKind::Button(_)))
            || self.dropdowns.contains_key(&id)
            || self.command_items.contains_key(&id)
            || !spec.focusable
            || !spec.hit_testable
            || self.menu_buttons.contains_key(&button)
            || match placement {
                OverlayPlacement::Anchor(anchor) => anchor != button,
                OverlayPlacement::Side(anchor) => {
                    anchor != button
                        || button >= menu
                        || !spec.parent.is_some_and(|parent| {
                            matches!(
                                self.by_node.get(&parent),
                                Some(Widget::Overlay(OverlayKind::Menu))
                            )
                        })
                }
                _ => true,
            }
        {
            return Err(bad());
        }
        self.menu_buttons.insert(button, menu);
        Ok(())
    }

    /// Registers a context menu on an existing hit-testable node. Secondary
    /// click uses the pointer as anchor; the keyboard Menu key uses focus.
    pub fn bind_context_menu(
        &mut self,
        scene: &Scene,
        anchor: NodeId,
        menu: NodeId,
    ) -> Result<(), WidgetError> {
        let bad = || WidgetError::InvalidOverlayLayout { node: menu };
        if !matches!(
            self.by_node.get(&menu),
            Some(Widget::Overlay(OverlayKind::Menu))
        ) || self
            .overlay_layouts
            .get(&menu)
            .is_none_or(|layout| layout.placement != OverlayPlacement::Context(anchor))
            || scene
                .widget_spec(anchor)
                .is_none_or(|spec| !spec.hit_testable)
            || self.context_menus.contains_key(&anchor)
        {
            return Err(bad());
        }
        self.context_menus.insert(anchor, menu);
        Ok(())
    }

    pub(super) fn menu_button(
        &mut self,
        scene: &mut Scene,
        trigger: NodeId,
    ) -> Result<bool, WidgetError> {
        let Some(&menu) = self.menu_buttons.get(&trigger) else {
            return Ok(false);
        };
        if self.enabled(trigger).is_none() {
            return Ok(true);
        }
        let side = matches!(
            self.overlay_layouts
                .get(&menu)
                .map(|layout| layout.placement),
            Some(OverlayPlacement::Side(_))
        );
        if side || (scene.modal_root().is_some() && self.is_toolbar_menu(menu)) {
            self.admit_layout_write(scene)?;
            let Some(root) = scene.modal_root() else {
                return Ok(true);
            };
            if !scene.in_subtree(root, trigger)
                || !scene
                    .reflow(|scene| self.reflow_scope(scene, Some(menu), self.dropdown_scale))?
            {
                return Ok(true);
            }
            scene.set_visible(menu, true)?;
            self.park_toolbar_focus(scene);
            if let Err(error) = scene.set_modal(Some(menu)) {
                scene.set_visible(menu, false)?;
                self.restore_toolbar_menu_focus(scene);
                return Err(error.into());
            }
            self.menu_parents.push(MenuParent { root, trigger });
            self.overlay = Some(menu);
            self.set_pressed(scene, None);
            self.set_key_press(scene, None);
            if scene
                .focus()
                .is_none_or(|node| !self.accepts_input_owner(scene, node))
            {
                scene.step_focus_filtered(FocusDirection::Forward, |scene, node| {
                    self.accepts_input_owner(scene, node)
                });
            }
        } else if scene.modal_root().is_none() {
            self.open_overlay(scene, menu)?;
        }
        Ok(true)
    }

    pub(super) fn menu_back(
        &mut self,
        scene: &mut Scene,
        current: NodeId,
    ) -> Result<bool, WidgetError> {
        let Some(parent) = self.menu_parents.pop() else {
            return Ok(false);
        };
        if scene.widget_clip(parent.root).is_none() {
            self.close_overlay(scene, current)?;
            return Ok(true);
        }
        scene.set_modal(Some(parent.root))?;
        scene.set_visible(current, false)?;
        self.overlay = Some(parent.root);
        self.set_pressed(scene, None);
        self.set_key_press(scene, None);
        let returned = self.accepts_input_owner(scene, parent.trigger)
            && scene.set_focus(Some(parent.trigger)).is_ok();
        if !returned
            && scene
                .focus()
                .is_none_or(|node| !self.accepts_input_owner(scene, node))
        {
            scene.set_focus(None)?;
            scene.step_focus_filtered(FocusDirection::Forward, |scene, node| {
                self.accepts_input_owner(scene, node)
            });
        }
        self.restore_toolbar_menu_focus(scene);
        Ok(true)
    }

    pub(super) fn context_input(
        &mut self,
        scene: &mut Scene,
        input: Input,
        target: Option<NodeId>,
        pointer: Option<PointPx>,
    ) -> Result<bool, WidgetError> {
        if scene.modal_root().is_some() || self.context_menus.is_empty() {
            return Ok(false);
        }
        let point = match input {
            Input::PointerButton {
                button: PointerButton::Secondary,
                phase: Phase::Released,
            } if scene.capture_owner().is_none() && pointer.is_some() => pointer,
            Input::Key {
                key: Key::Context,
                phase: Phase::Pressed,
            } => None,
            _ => return Ok(false),
        };
        let Some(menu) = std::iter::successors(target, |&node| scene.widget_spec(node)?.parent)
            .find_map(|node| self.context_menus.get(&node).copied())
        else {
            return Ok(false);
        };
        self.open_context_menu(scene, menu, point)?;
        Ok(true)
    }
}
