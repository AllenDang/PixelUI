//! Physical and keyboard handling for typed controls.

use super::*;

impl Widgets {
    pub(crate) fn input(
        &mut self,
        scene: &mut Scene,
        event: Input,
        route: Routing,
        pointer: Option<PointPx>,
        scale: f64,
    ) -> Result<Option<WidgetEvent>, WidgetError> {
        if route.focus_changed {
            self.set_key_press(scene, None);
        }
        match event {
            Input::WindowFocused { focused: false } => {
                self.set_pressed(scene, None);
                self.set_key_press(scene, None);
            }
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Pressed,
            } => {
                let pressed = pointer.and_then(|position| {
                    let node = self.widget_hit_test(scene, position, scale)?;
                    let (_, kind) = self.enabled(node)?;
                    if Some(node) != route.target || scene.capture_owner() != Some(node) {
                        return None;
                    }
                    if !self.accepts_input_owner(scene, node) {
                        return None;
                    }
                    let step = if matches!(kind, ControlKind::Stepper(_)) {
                        Some(
                            pixel::stepper_parts(
                                scene.widget_bounds(node)?,
                                self.control_scale(scale),
                            )
                            .direction(position)?,
                        )
                    } else {
                        None
                    };
                    Some(PointerPress {
                        node,
                        step,
                        capture_version: scene.capture_version(),
                    })
                });
                self.set_pressed(scene, pressed);
                if let Some(press) = pressed {
                    return self.track_slider(scene, press.node, pointer, scale);
                }
            }
            Input::PointerMoved { .. } => {
                if let Some(press) = self.pressed {
                    if scene.capture_owner() == Some(press.node)
                        && scene.capture_version() == press.capture_version
                        && self.accepts_input_owner(scene, press.node)
                    {
                        return self.track_slider(scene, press.node, pointer, scale);
                    }
                    self.set_pressed(scene, None);
                }
            }
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Released,
            } => {
                let armed = self.pressed;
                self.set_pressed(scene, None);
                if let Some(press) = armed.filter(|p| {
                    let version = scene.capture_version();
                    Some(p.node) == route.target
                        && self.accepts_input_owner(scene, p.node)
                        && ((scene.capture_owner() == Some(p.node) && version == p.capture_version)
                            || (route.released_capture == Some(p.node)
                                && version == p.capture_version.wrapping_add(1)))
                }) && let Some(position) =
                    pointer.filter(|&p| self.widget_hit_test(scene, p, scale) == Some(press.node))
                {
                    if let Some(direction) = press.step {
                        if let Some((id, ControlKind::Stepper(_))) = self.enabled(press.node)
                            && let Some(bounds) = scene.widget_bounds(press.node)
                            && pixel::stepper_parts(bounds, self.control_scale(scale))
                                .direction(position)
                                == Some(direction)
                        {
                            return self.emit(scene, id, ControlAction::Step(direction));
                        }
                    } else {
                        return self.activate(scene, press.node);
                    }
                }
            }
            Input::Key { key, phase } => match (key, phase, route.target) {
                (Key::Enter | Key::Space, Phase::Pressed, Some(node))
                    if self.key_press.is_none()
                        && (matches!(self.by_node.get(&node), Some(Widget::List(_)))
                            || self.enabled(node).is_some_and(|(_, kind)| {
                                !matches!(kind, ControlKind::Slider(_) | ControlKind::Stepper(_))
                            })) =>
                {
                    self.set_key_press(
                        scene,
                        Some(KeyPress {
                            key,
                            node,
                            focus_version: scene.focus_version(),
                        }),
                    );
                }
                (Key::Enter | Key::Space, Phase::Released, target) => {
                    let armed = self.set_key_press(scene, None);
                    if let Some(press) = armed
                        && key == press.key
                        && target == Some(press.node)
                        && scene.focus_version() == press.focus_version
                    {
                        return self.activate(scene, press.node);
                    }
                }
                (Key::Up | Key::Down | Key::Home | Key::End, Phase::Pressed, Some(node))
                    if self.navigate_accordion(scene, node, key) =>
                {
                    self.set_key_press(scene, None);
                }
                (Key::Left | Key::Down | Key::Right | Key::Up, Phase::Pressed, Some(node)) => {
                    let forward = matches!(key, Key::Right | Key::Down);
                    if let Some((id, kind)) = self.enabled(node) {
                        if self.inline_range_move_day(scene, node, key)?
                            || self.picker_popup_move_day(scene, node, key)
                        {
                            return Ok(None);
                        }
                        if key == Key::Down
                            && (self.dropdowns.contains_key(&id)
                                || self.picker_aliases.contains_key(&node))
                        {
                            return self.activate(scene, node);
                        }
                        if matches!(kind, ControlKind::Slider(_) | ControlKind::Stepper(_)) {
                            let direction = if forward {
                                StepDirection::Increase
                            } else {
                                StepDirection::Decrease
                            };
                            return self.emit(scene, id, ControlAction::Step(direction));
                        }
                        if let Some((group, _)) = kind.choice() {
                            use crate::scene::FocusDirection;
                            let direction = if forward {
                                FocusDirection::Forward
                            } else {
                                FocusDirection::Backward
                            };
                            let next = scene.step_focus_filtered(direction, |scene, target| {
                                if !self.accepts_input_owner(scene, target) {
                                    return false;
                                }
                                self.enabled(target)
                                    .and_then(|(_, kind)| kind.choice())
                                    .is_some_and(|(next_group, _)| group == next_group)
                            });
                            self.set_key_press(scene, None);
                            if let Some(next) = next {
                                return self.activate(scene, next);
                            }
                        }
                    }
                }
                _ => {}
            },
            _ => {}
        }
        Ok(None)
    }

    pub(super) fn control_parts(&self, node: NodeId) -> Option<(ControlId, &str, Option<&Skin>)> {
        match self.by_node.get(&node)? {
            Widget::Control {
                id, label, skin, ..
            } => Some((*id, label, skin.as_ref())),
            Widget::CommandItem { id } => match self.by_node.get(&self.control_node(*id)?)? {
                Widget::Control { label, .. } => Some((*id, label, None)),
                _ => None,
            },
            _ => None,
        }
    }

    pub(super) fn invalidate_command_items(&self, scene: &mut Scene, id: ControlId) {
        for &node in self.command_items.get(&id).into_iter().flatten() {
            scene.invalidate_content(node);
        }
    }

    pub(super) fn enabled(&self, node: NodeId) -> Option<(ControlId, ControlKind)> {
        let (id, _, _) = self.control_parts(node)?;
        let spec = self.controls.state(id)?;
        spec.enabled.then_some((id, spec.kind))
    }

    pub(super) fn set_hovered_control(&mut self, scene: &mut Scene, next: Option<NodeId>) {
        let old = self.hovered_control;
        if old != next {
            self.hovered_control = next;
            self.invalidate_range_hover(scene, old, next);
            for node in old.into_iter().chain(next) {
                scene.invalidate_content(node);
            }
        }
    }

    pub(super) fn set_pressed(&mut self, scene: &mut Scene, next: Option<PointerPress>) {
        if self.pressed != next {
            if let Some(old) = self.pressed {
                scene.invalidate_content(old.node);
            }
            if let Some(next) = next {
                scene.invalidate_content(next.node);
            }
            self.pressed = next;
        }
    }

    pub(super) fn set_key_press(
        &mut self,
        scene: &mut Scene,
        next: Option<KeyPress>,
    ) -> Option<KeyPress> {
        let old = self.key_press;
        if old != next {
            self.key_press = next;
            if let Some(press) = old {
                scene.invalidate_content(press.node);
            }
            if let Some(press) = next {
                scene.invalidate_content(press.node);
            }
        }
        old
    }

    pub(super) fn activate(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
    ) -> Result<Option<WidgetEvent>, WidgetError> {
        if !self.accepts_input_owner(scene, node) {
            return Ok(None);
        }
        if self.menu_button(scene, node)? {
            return Ok(None);
        }
        if let Some((id, kind)) = self.enabled(node)
            && !matches!(kind, ControlKind::Slider(_) | ControlKind::Stepper(_))
        {
            let event = self.emit(scene, id, ControlAction::Activate)?;
            if event.is_some()
                && matches!(self.by_node.get(&node), Some(Widget::CommandItem { .. }))
                && let Some(menu) = scene.modal_root()
                && matches!(
                    self.by_node.get(&menu),
                    Some(Widget::Overlay(OverlayKind::Menu))
                )
            {
                self.close_overlay(scene, menu)?;
            }
            Ok(event.map(|event| WidgetEvent { node, ..event }))
        } else {
            Ok(None)
        }
    }

    fn track_slider(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        pointer: Option<PointPx>,
        scale: f64,
    ) -> Result<Option<WidgetEvent>, WidgetError> {
        let Some((id, ControlKind::Slider(slider))) = self.enabled(node) else {
            return Ok(None);
        };
        let (Some(point), Some(bounds)) = (pointer, scene.widget_bounds(node)) else {
            return Ok(None);
        };
        let axis = pixel::slider_axis(bounds, scale, self.theme.padding);
        self.emit(
            scene,
            id,
            ControlAction::SetValue(slider_value_at(slider, axis, point.x)),
        )
    }

    pub(super) fn emit(
        &mut self,
        scene: &mut Scene,
        id: ControlId,
        action: ControlAction,
    ) -> Result<Option<WidgetEvent>, WidgetError> {
        // Managed aliases do not outlive the original control's scene node.
        // Direct callers of `perform` still get a validation error.
        if self
            .control_node(id)
            .is_some_and(|node| !scene.contains_node(node))
        {
            return Ok(None);
        }
        let mut event = self.perform(scene, id, action)?;
        if event.change == ControlChange::Unchanged
            && action == ControlAction::Activate
            && (self.inline_range_day(scene, event.node)
                || self.picker_popup_selected_day(scene, event.node))
        {
            event.change = ControlChange::Activated;
        }
        Ok((event.change != ControlChange::Unchanged).then_some(event))
    }
}

pub(super) fn slider_value_at(slider: SteppedValue, bounds: RectPx, x: i32) -> i32 {
    let width = i64::from(bounds.right) - i64::from(bounds.left) - 1;
    if width <= 0 {
        return slider.min;
    }
    let position = (i64::from(x) - i64::from(bounds.left)).clamp(0, width);
    let steps = (i64::from(slider.max) - i64::from(slider.min)) / i64::from(slider.step);
    let numerator = position as u64 * steps as u64;
    let width = width as u64;
    let index = numerator / width + u64::from(numerator % width * 2 >= width);
    (i64::from(slider.min) + index as i64 * i64::from(slider.step)) as i32
}
