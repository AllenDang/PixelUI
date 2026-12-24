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

    /// Groups already-bound sibling menu buttons in Left/Right navigation order.
    /// Headings must be in window content, anchor top-level menus, and belong to
    /// at most one bar. An empty slice does nothing.
    ///
    /// Down opens the focused heading. While open, entering another enabled
    /// heading switches menus; Left/Right wrap unless a submenu handles the key.
    pub fn bind_menu_bar(&mut self, scene: &Scene, headings: &[NodeId]) -> Result<(), WidgetError> {
        let Some(&first) = headings.first() else {
            return Ok(());
        };
        let bad = |node| WidgetError::InvalidOverlayLayout { node };
        let parent = scene.widget_spec(first).ok_or_else(|| bad(first))?.parent;
        for (index, &heading) in headings.iter().enumerate() {
            let menu = self.menu_bar_menu(heading).ok_or_else(|| bad(heading))?;
            if scene
                .widget_spec(heading)
                .is_none_or(|spec| spec.parent != parent)
                || self.placement_scope(scene, heading).is_some()
                || !scene.contains_node(menu)
                || headings[..index].contains(&heading)
                || self.menu_bar(heading).is_some()
            {
                return Err(bad(heading));
            }
        }
        self.menu_bars.push(headings.to_vec());
        Ok(())
    }

    pub(super) fn menu_bar(&self, heading: NodeId) -> Option<&[NodeId]> {
        self.menu_bars
            .iter()
            .find(|bar| bar.contains(&heading))
            .map(Vec::as_slice)
    }

    fn menu_bar_menu(&self, heading: NodeId) -> Option<NodeId> {
        let &menu = self.menu_buttons.get(&heading)?;
        (!self.is_toolbar_menu(menu)
            && self.overlay_layouts.get(&menu)?.placement == OverlayPlacement::Anchor(heading))
        .then_some(menu)
    }

    pub(super) fn menu_bar_heading(&self, current: NodeId) -> Option<NodeId> {
        let root = self
            .menu_parents
            .first()
            .map_or(current, |parent| parent.root);
        let OverlayPlacement::Anchor(heading) = self.overlay_layouts.get(&root)?.placement else {
            return None;
        };
        (self.overlay == Some(current)
            && self.menu_bar_menu(heading) == Some(root)
            && self.menu_bar(heading).is_some())
        .then_some(heading)
    }

    fn live_menu_bar_heading(&self, scene: &Scene, heading: NodeId) -> bool {
        self.accepts_input_owner(scene, heading)
            && scene.widget_clip(heading).is_some()
            && self
                .menu_bar_menu(heading)
                .is_some_and(|menu| scene.contains_node(menu))
    }

    pub(super) fn menu_bar_down(
        &mut self,
        scene: &mut Scene,
        heading: NodeId,
    ) -> Result<bool, WidgetError> {
        if scene.focus() != Some(heading)
            || self.menu_bar(heading).is_none()
            || !self.live_menu_bar_heading(scene, heading)
        {
            return Ok(false);
        }
        self.menu_button(scene, heading)
    }

    pub(super) fn menu_bar_step(
        &mut self,
        scene: &mut Scene,
        current: NodeId,
        backwards: bool,
    ) -> Result<(), WidgetError> {
        let Some(heading) = self.menu_bar_heading(current) else {
            return Ok(());
        };
        let bar = self.menu_bar(heading).unwrap();
        let index = bar.iter().position(|&node| node == heading).unwrap();
        let count = bar.len();
        for offset in 1..count {
            let next_index = (index + if backwards { count - offset } else { offset }) % count;
            let next = self.menu_bar(heading).unwrap()[next_index];
            if self.live_menu_bar_heading(scene, next)
                && self.switch_menu_bar(scene, current, next)?
            {
                break;
            }
        }
        Ok(())
    }

    pub(super) fn menu_bar_pointer(
        &mut self,
        scene: &mut Scene,
        current: NodeId,
        position: PointPx,
    ) -> Result<bool, WidgetError> {
        let Some(heading) = self.menu_bar_heading(current) else {
            return Ok(false);
        };
        if scene.capture_owner().is_some() {
            return Ok(false);
        }
        let bar = self.menu_bar(heading).unwrap();
        // Popup surfaces (including parked parents) cover headings even where
        // they have no hit-testable row. Never route pointer input outside the modal.
        let covered = std::iter::once(current)
            .chain(self.menu_parents.iter().map(|parent| parent.root))
            .any(|root| {
                scene
                    .widget_clip(root)
                    .is_some_and(|clip| clip.contains(position))
            });
        let over = if !covered
            && bar.iter().any(|&node| {
                scene
                    .widget_clip(node)
                    .is_some_and(|clip| clip.contains(position))
            }) {
            let hits: Vec<_> = scene
                .paint_commands()
                .filter(|fill| {
                    fill.bounds.contains(position)
                        && self.custom_hit(fill, position, self.dropdown_scale)
                })
                .map(|fill| fill.node)
                .collect();
            hits.into_iter()
                .rev()
                .find(|&node| {
                    scene
                        .widget_spec(node)
                        .is_some_and(|spec| spec.hit_testable)
                })
                .filter(|node| bar.contains(node))
        } else {
            None
        };
        let before = std::mem::replace(&mut self.menu_bar_hover, over);
        if let Some(next) = over
            && Some(next) != before
            && next != heading
            && self.live_menu_bar_heading(scene, next)
        {
            return self.switch_menu_bar(scene, current, next);
        }
        Ok(false)
    }

    fn switch_menu_bar(
        &mut self,
        scene: &mut Scene,
        current: NodeId,
        heading: NodeId,
    ) -> Result<bool, WidgetError> {
        let Some(menu) = self.menu_bar_menu(heading) else {
            return Ok(false);
        };
        self.admit_layout_write(scene)?;
        if !self.place_modal_overlay(scene, menu, false)? {
            return Ok(false);
        }
        if let Some(opener) = scene.modal_opener() {
            scene.redirect_modal_return(opener, heading);
        }
        self.refresh_modal_restore(scene);
        if let Some(previous) = self.menu_bar_heading(current) {
            scene.invalidate_content(previous);
            scene.invalidate_content(heading);
        }
        self.overlay = Some(menu);
        scene.set_visible(current, false)?;
        for parent in self.menu_parents.drain(..) {
            let _ = scene.set_visible(parent.root, false);
        }
        self.restore_toolbar_menu_focus(scene);
        self.hide_tooltip(scene);
        self.cancel_drag();
        self.set_pressed(scene, None);
        self.set_hovered_control(scene, None);
        self.set_key_press(scene, None);
        if scene
            .focus()
            .is_none_or(|node| !self.accepts_input_owner(scene, node))
        {
            scene.step_focus_filtered(FocusDirection::Forward, |scene, node| {
                self.accepts_input_owner(scene, node)
            });
        }
        Ok(true)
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
            if !scene.in_subtree(root, trigger) || !self.place_modal_overlay(scene, menu, true)? {
                return Ok(true);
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
            if self.menu_bar(trigger).is_some() && self.menu_bar_menu(trigger) == Some(menu) {
                let hover = self.hovered_control.filter(|&node| node == trigger);
                if self.open_anchored_popup(scene, trigger, menu)? {
                    self.menu_bar_hover = hover;
                }
            } else {
                self.open_overlay(scene, menu)?;
            }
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
