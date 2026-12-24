//! Opening, closing and reconciling retained focus scopes.

use std::ops::ControlFlow;

use super::*;

use crate::scene::FocusDirection;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayKind {
    Dialog,
    Alert,
    Sheet,
    Popup,
    Menu,
}

impl Widgets {
    /// The overlay node (inserted last) and its children are retained scene nodes. Configure
    /// the root initially hidden. Opening acquires a focus scope; closing restores live focus.
    pub fn open_overlay(&mut self, scene: &mut Scene, node: NodeId) -> Result<(), WidgetError> {
        if !matches!(self.by_node.get(&node), Some(Widget::Overlay(_))) {
            return Err(WidgetError::NotOverlay { node });
        }
        if scene.modal_root() == Some(node) {
            return Ok(());
        }
        if scene.modal_root().is_some() {
            return Err(WidgetError::OverlayBusy);
        }
        self.dismiss_combo(scene)?;
        self.admit_layout_write(scene)?;
        if !self.place_modal_overlay(scene, node, true)? {
            return Ok(());
        }
        self.refresh_modal_restore(scene);
        self.overlay = Some(node);
        if let Some(heading) = self.menu_bar_heading(node) {
            scene.invalidate_content(heading);
        }
        self.hide_tooltip(scene);
        self.cancel_drag();
        self.set_pressed(scene, None);
        self.set_hovered_control(scene, None);
        self.set_key_press(scene, None);
        if scene
            .focus()
            .is_none_or(|focus| !self.accepts_input_owner(scene, focus))
        {
            scene.step_focus_filtered(FocusDirection::Forward, |scene, node| {
                self.accepts_input_owner(scene, node)
            });
        }
        self.dialog_cancel_focus(scene, node);
        Ok(())
    }

    pub(super) fn place_modal_overlay(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        park_toolbar_focus: bool,
    ) -> Result<bool, WidgetError> {
        scene.reflow(|scene| {
            let was_visible = scene.widget_spec(node).is_some_and(|spec| spec.visible);
            // Nested writers need the destination's clip, but the old modal
            // keeps input until placement succeeds and the new modal takes over.
            scene.set_visible(node, true)?;
            let opened = self
                .reflow_scope(scene, Some(node), self.dropdown_scale)
                .and_then(|placed| {
                    if !placed {
                        return Ok(false);
                    }
                    if park_toolbar_focus {
                        self.park_toolbar_focus(scene);
                    }
                    if let Err(error) = scene.set_modal(Some(node)) {
                        if park_toolbar_focus {
                            self.restore_toolbar_menu_focus(scene);
                        }
                        return Err(error.into());
                    }
                    Ok(true)
                });
            if !matches!(opened, Ok(true)) {
                scene.set_visible(node, was_visible)?;
            }
            opened
        })
    }

    pub(super) fn open_anchored_popup(
        &mut self,
        scene: &mut Scene,
        trigger: NodeId,
        popup: NodeId,
    ) -> Result<bool, WidgetError> {
        if scene.modal_root().is_some() || scene.widget_clip(trigger).is_none() {
            return Ok(false);
        }
        self.focus_widget(scene, Some(trigger))?;
        self.open_overlay(scene, popup)?;
        Ok(scene.modal_root() == Some(popup))
    }

    pub fn close_overlay(&mut self, scene: &mut Scene, node: NodeId) -> Result<(), WidgetError> {
        if !matches!(self.by_node.get(&node), Some(Widget::Overlay(_))) {
            return Err(WidgetError::NotOverlay { node });
        }
        if self.overlay == Some(node)
            && self.is_toolbar_menu(node)
            && !self.menu_parents.is_empty()
            && self.menu_back(scene, node)?
        {
            return Ok(());
        }
        if self.overlay == Some(node) || self.menu_parents.iter().any(|parent| parent.root == node)
        {
            let heading = self
                .overlay
                .and_then(|active| self.menu_bar_heading(active));
            if let Some(heading) = heading {
                scene.invalidate_content(heading);
            }
            let opener = scene.modal_opener();
            if let Some(active) = self.overlay.take() {
                self.refresh_modal_restore(scene);
                scene.set_modal(None)?;
                self.restore_toolbar_menu_focus(scene);
                let _ = scene.set_visible(active, false);
            }
            for parent in self.menu_parents.drain(..) {
                let _ = scene.set_visible(parent.root, false);
            }
            self.menu_point = None;
            self.menu_bar_hover = None;
            // A switch may have outlived the original modal opener.
            if let Some(heading) = heading
                && self.accepts_input_owner(scene, heading)
                && scene.widget_clip(heading).is_some()
            {
                scene.set_focus(Some(heading))?;
            }
            if let Some(opener) = opener {
                self.defer_toast_modal_focus(scene, opener);
            }
        }
        scene.set_visible(node, false)?;
        self.set_pressed(scene, None);
        self.set_hovered_control(scene, None);
        self.set_key_press(scene, None);
        Ok(())
    }

    pub(crate) fn reconcile_overlay(&mut self, scene: &mut Scene) {
        if let Some(node) = self.overlay
            && scene.modal_root() != Some(node)
        {
            if let Some(heading) = self.menu_bar_heading(node) {
                scene.invalidate_content(heading);
            }
            self.overlay = None;
            self.restore_toolbar_menu_focus(scene);
            let _ = scene.set_visible(node, false);
            for parent in self.menu_parents.drain(..) {
                let _ = scene.set_visible(parent.root, false);
            }
            self.menu_point = None;
            self.menu_bar_hover = None;
            self.set_pressed(scene, None);
            self.set_hovered_control(scene, None);
            self.set_key_press(scene, None);
        }
    }
}

impl Widgets {
    /// `Break` claims the event, even when the overlay emits no application message.
    pub(super) fn overlay_input(
        &mut self,
        scene: &mut Scene,
        event: Input,
        route: Routing,
        pointer: Option<PointPx>,
    ) -> Result<ControlFlow<Option<WidgetMessage>>, WidgetError> {
        if matches!(
            event,
            Input::PointerLeft | Input::WindowFocused { focused: false }
        ) {
            self.menu_bar_hover = None;
        }
        if scene.modal_root().is_none()
            && matches!(
                event,
                Input::Key {
                    key: Key::Down,
                    phase: Phase::Pressed
                }
            )
            && let Some(heading) = route.target
            && self.menu_bar_down(scene, heading)?
        {
            return Ok(ControlFlow::Break(None));
        }
        if let Some(node) = scene.modal_root()
            && let Some(Widget::Overlay(kind)) = self.by_node.get(&node)
        {
            let kind = *kind;
            let escape = matches!(
                event,
                Input::Key {
                    key: Key::Escape,
                    phase: Phase::Pressed
                }
            );
            let outside = matches!(kind, OverlayKind::Popup | OverlayKind::Menu)
                && route.target.is_none()
                && pointer.is_some_and(|p| {
                    scene
                        .widget_clip(node)
                        .is_some_and(|rect| !rect.contains(p))
                })
                && matches!(
                    event,
                    Input::PointerButton {
                        button: PointerButton::Primary,
                        phase: Phase::Pressed
                    }
                );
            if kind == OverlayKind::Menu {
                if let Input::PointerMoved { position } = event
                    && self.menu_bar_pointer(scene, node, position)?
                {
                    return Ok(ControlFlow::Break(None));
                }
                let back = escape
                    || matches!(
                        event,
                        Input::Key {
                            key: Key::Left,
                            phase: Phase::Pressed
                        }
                    );
                if back && self.menu_back(scene, node)? {
                    return Ok(ControlFlow::Break(None));
                }
                if matches!(
                    event,
                    Input::Key {
                        key: Key::Right,
                        phase: Phase::Pressed
                    }
                ) && let Some(trigger) = route.target
                    && self.menu_button(scene, trigger)?
                {
                    return Ok(ControlFlow::Break(None));
                }
                if let Input::Key {
                    key: key @ (Key::Left | Key::Right),
                    phase: Phase::Pressed,
                } = event
                {
                    self.menu_bar_step(scene, node, key == Key::Left)?;
                    return Ok(ControlFlow::Break(None));
                }
            }
            if escape || outside {
                if let Some(message) = self.dismiss_picker_popup(scene, node, escape)? {
                    return Ok(ControlFlow::Break(message));
                }
                self.close_overlay(scene, node)?;
                if matches!(self.select_parts.get(&node), Some((_, select::Part::Popup))) {
                    return Ok(ControlFlow::Break(None));
                }
                return Ok(ControlFlow::Break(Some(
                    if matches!(
                        kind,
                        OverlayKind::Dialog | OverlayKind::Alert | OverlayKind::Sheet
                    ) && self.overlay_layouts.contains_key(&node)
                    {
                        WidgetMessage::DialogResolved {
                            node,
                            outcome: DialogOutcome::Dismissed,
                        }
                    } else {
                        WidgetMessage::OverlayDismissed { node, kind }
                    },
                )));
            }
            if kind == OverlayKind::Menu
                && let Input::Key {
                    key: Key::Up | Key::Down,
                    phase: Phase::Pressed,
                } = event
            {
                self.set_key_press(scene, None);
                let direction = if matches!(event, Input::Key { key: Key::Up, .. }) {
                    FocusDirection::Backward
                } else {
                    FocusDirection::Forward
                };
                scene.step_focus_filtered(direction, |scene, node| {
                    self.accepts_input_owner(scene, node)
                });
                return Ok(ControlFlow::Break(None));
            }
            if matches!(
                kind,
                OverlayKind::Menu
                    | OverlayKind::Dialog
                    | OverlayKind::Alert
                    | OverlayKind::Sheet
                    | OverlayKind::Popup
            ) && let Input::Key {
                key: Key::Tab(direction),
                phase: Phase::Pressed,
            } = event
                && scene
                    .focus()
                    .is_some_and(|node| !self.accepts_input_owner(scene, node))
            {
                scene.step_focus_filtered(direction, |scene, node| {
                    self.accepts_input_owner(scene, node)
                });
                return Ok(ControlFlow::Break(None));
            }
        }
        Ok(ControlFlow::Continue(()))
    }
}
