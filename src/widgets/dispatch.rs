//! Route typed scene input to the retained widgets that own it.

use super::*;
use std::ops::ControlFlow;

impl Widgets {
    pub(crate) fn dispatch(
        &mut self,
        scene: &mut Scene,
        event: Input,
        route: Routing,
        pointer: Option<PointPx>,
        scale: f64,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        self.reconcile_overlay(scene);
        #[cfg(feature = "text-widgets")]
        self.combo_check_focus(scene, event, route.target)?;
        self.custom
            .before_input(scene, event, route, pointer, scale);
        match event {
            Input::PointerMoved { .. } => {
                let target = route.target.filter(|&node| {
                    scene.capture_owner().is_none() && self.enabled(node).is_some()
                });
                self.set_hovered_control(scene, target);
            }
            Input::PointerButton {
                phase: Phase::Released,
                ..
            } => {
                let target = route
                    .target
                    .and(pointer)
                    .and_then(|point| self.widget_hit_test(scene, point, scale))
                    .filter(|&node| {
                        scene.capture_owner().is_none() && self.enabled(node).is_some()
                    });
                self.set_hovered_control(scene, target);
            }
            Input::PointerLeft
            | Input::Scroll { .. }
            | Input::PointerButton {
                phase: Phase::Pressed,
                ..
            }
            | Input::WindowFocused { focused: false }
            | Input::Key {
                phase: Phase::Pressed,
                ..
            } => self.set_hovered_control(scene, None),
            _ => {}
        }
        if !self.tooltips.is_empty() {
            self.tooltip_input(scene, event, route.target, std::time::Instant::now());
        }
        if let Some(message) = self.recorder_input(scene, event)? {
            self.set_key_press(scene, None);
            return Ok(message);
        }
        if self.context_input(scene, event, route.target, pointer)? {
            return Ok(None);
        }
        if let Input::Key {
            key: Key::Command(shortcut),
            phase: Phase::Pressed,
        } = event
        {
            self.set_key_press(scene, None);
            return self
                .shortcut_event(scene, shortcut)?
                .map(|event| self.control_message(scene, event))
                .transpose()
                .map(Option::flatten);
        }
        if route.focus_changed
            || self.key_press.is_some_and(|press| {
                scene.focus() != Some(press.node) || scene.focus_version() != press.focus_version
            })
        {
            self.set_key_press(scene, None);
        }
        let primary = match event {
            Input::PointerButton {
                button: PointerButton::Primary,
                phase,
            } => Some(phase),
            _ => None,
        };
        if primary == Some(Phase::Pressed) {
            self.cancel_drag();
            self.composite_capture = route
                .target
                .filter(|&node| {
                    if self.custom.contains_key(&node) {
                        return false;
                    }
                    scene.capture_owner() == Some(node)
                        && pointer.and_then(|point| self.widget_hit_test(scene, point, scale))
                            == Some(node)
                })
                .map(|node| (node, scene.capture_version()));
        }
        let primary_release = primary == Some(Phase::Released);
        let capture = self
            .composite_capture
            .filter(|&(node, version)| {
                (scene.capture_owner() == Some(node) && scene.capture_version() == version)
                    || (primary_release
                        && route.released_capture == Some(node)
                        && scene.capture_version() == version.wrapping_add(1))
            })
            .map(|(node, _)| node);
        if primary_release || capture.is_none() {
            self.composite_capture = None;
        }
        if self.canvas_drag.is_some_and(|node| capture != Some(node)) {
            self.cancel_drag();
        }
        let released_list = if primary_release {
            self.take_list_press(scene)
        } else {
            if self.list_press.is_some_and(|press| {
                scene.capture_owner() != Some(press.node)
                    || scene.capture_version() != press.capture_version
            }) {
                self.take_list_press(scene);
            }
            None
        };
        if matches!(
            event,
            Input::Key {
                key: Key::Escape,
                phase: Phase::Pressed
            }
        ) && self.list_press.is_some_and(|press| press.origin.is_some())
        {
            self.take_list_press(scene);
            return Ok(None);
        }
        if matches!(
            event,
            Input::Key {
                key: Key::Escape,
                phase: Phase::Pressed
            }
        ) && let Some(message) = self.picker_escape(scene, route.target)?
        {
            return Ok(message);
        }
        if let ControlFlow::Break(message) = self.overlay_input(scene, event, route, pointer)? {
            return Ok(message);
        }
        if matches!(
            event,
            Input::Key {
                key: Key::Escape,
                phase: Phase::Pressed,
            }
        ) && self.toast_escape(scene)
        {
            return Ok(None);
        }
        #[cfg(feature = "text-widgets")]
        if let Input::Key {
            key,
            phase: Phase::Pressed,
        } = event
            && let Some(node) = route.target
            && let Some(message) = self
                .combo_key(scene, node, key)
                .or_else(|| self.number_key(scene, node, key))
                .or_else(|| self.select_query_key(scene, node, key))
        {
            return Ok(message);
        }
        #[cfg(feature = "text-widgets")]
        if let (
            Input::Key {
                key,
                phase: Phase::Pressed,
            },
            Some(node),
        ) = (event, route.target)
            && self.search_suggestion_key(scene, node, key, scale)
        {
            return Ok(None);
        }
        #[cfg(feature = "text-widgets")]
        if let (
            Input::Key {
                key: Key::Enter,
                phase: Phase::Pressed,
            },
            Some(node),
        ) = (event, route.target)
            && let Some(button) = self.text_submit_button(scene, node)
        {
            return self
                .activate(scene, button)?
                .map(|event| self.control_message(scene, event))
                .transpose()
                .map(Option::flatten);
        }
        #[cfg(feature = "text-widgets")]
        if route.target.is_some_and(|node| {
            self.suggestion_composition_active(node)
                || self.asset_grid_composing(node)
                || self.tree_result_composing(node)
        }) {
            return Ok(None);
        }
        if let Some(message) = self.range_pointer(scene, event, route, pointer, scale)? {
            return Ok(message);
        }
        if let ControlFlow::Break(message) = self.custom.input(scene, event, route, pointer, scale)
        {
            let message = self.floating_input(scene, message, scale)?;
            let message = self.toast_button_message(scene, message)?;
            return self.picker_primitive_message(scene, message);
        }
        if let Some(node) = route.target
            && let Some(bounds) = scene.widget_bounds(node)
        {
            let list_drag = matches!(event, Input::PointerMoved { .. })
                && self
                    .list_press
                    .is_some_and(|press| press.node == node && press.origin.is_some());
            let hit = if (matches!(event, Input::PointerButton { .. } | Input::Scroll { .. })
                || list_drag)
                && matches!(
                    self.by_node.get(&node),
                    Some(
                        Widget::List(_)
                            | Widget::PixelCanvas(_)
                            | Widget::Table(_)
                            | Widget::Outline(_)
                            | Widget::VirtualGrid(_)
                    )
                ) {
                pointer.filter(|&p| self.widget_hit_test(scene, p, scale) == Some(node))
            } else {
                None
            };
            if let Input::Scroll {
                delta_x_px,
                delta_y_px,
            } = event
                && !matches!(self.by_node.get(&node), Some(Widget::PixelCanvas(_)))
            {
                self.scroll_ancestor(scene, node, scale, delta_x_px, delta_y_px);
                self.refresh_list_drop(scene, pointer, scale);
                return Ok(None);
            }
            match self.by_node.get_mut(&node) {
                Some(Widget::List(list)) => {
                    let context = list::ListInput {
                        node,
                        bounds,
                        scale,
                        event,
                        hit,
                        last_press: released_list,
                        released_capture: route.released_capture,
                    };
                    if let ControlFlow::Break(message) =
                        list.input(scene, context, &mut self.key_press, &mut self.list_press)
                    {
                        let message = self.picker_list_message(scene, message);
                        #[cfg(feature = "text-widgets")]
                        {
                            let message = self.combo_list_message(scene, message)?;
                            return self.select_list_message(scene, message);
                        }
                        #[cfg(not(feature = "text-widgets"))]
                        return Ok(message);
                    }
                }
                Some(Widget::VirtualGrid(grid)) => {
                    let (changed, message) = grid.input(node, bounds, scale, event, hit);
                    if changed {
                        scene.invalidate_content(node);
                    }
                    #[cfg(feature = "text-widgets")]
                    let message = self.asset_grid_message(
                        scene,
                        message,
                        matches!(
                            event,
                            Input::PointerButton {
                                phase: Phase::Pressed,
                                ..
                            } | Input::Key {
                                key: Key::Enter | Key::Space,
                                phase: Phase::Pressed
                            }
                        ),
                    )?;
                    return Ok(message);
                }
                Some(Widget::ScrollArea(area)) => {
                    if area.input(bounds, scale, event, pointer, capture == Some(node)) {
                        scene.invalidate_content(node);
                    }
                    return Ok(None);
                }
                Some(Widget::Splitter(split)) => {
                    let Some(container) = scene.widget_bounds(split.container) else {
                        return Ok(None);
                    };
                    let message = split.input(
                        node,
                        bounds,
                        container,
                        event,
                        pointer,
                        (scene.capture_owner() == Some(node)).then(|| scene.capture_version()),
                    );
                    if message.is_some() {
                        scene.invalidate_content(node);
                    }
                    return Ok(message);
                }
                Some(Widget::Outline(outline)) => {
                    let (changed, message) = outline.input(node, bounds, scale, event, hit);
                    if changed {
                        scene.invalidate_content(node);
                    }
                    #[cfg(feature = "text-widgets")]
                    let message = self.tree_result_message(scene, message)?;
                    return Ok(message);
                }
                Some(Widget::Table(table)) => {
                    let input = super::table_view::TablePointer {
                        point: pointer,
                        captured: capture == Some(node),
                        hit: hit.is_some(),
                        focus_version: scene.focus_version(),
                    };
                    let (changed, message) = table.input(node, bounds, scale, event, input);
                    if changed {
                        scene.invalidate_content(node);
                    }
                    return Ok(message);
                }
                Some(Widget::PixelCanvas(_)) => {
                    if let ControlFlow::Break(message) =
                        self.canvas_input(scene, node, bounds, scale, event, hit)
                    {
                        return Ok(message);
                    }
                }
                _ => {}
            }
        }
        self.input(scene, event, route, pointer, scale)?
            .map(|event| self.control_message(scene, event))
            .transpose()
            .map(Option::flatten)
    }
}
