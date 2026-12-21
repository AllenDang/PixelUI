//! Normalize native input and dispatch it to the retained scene.

use super::*;

impl Panel {
    pub(super) fn event(
        &mut self,
        event: WindowEvent,
        clipboard: bool,
    ) -> Result<(), SceneAppError> {
        #[cfg(not(feature = "widgets"))]
        let _ = clipboard;
        #[cfg(feature = "perf-tools")]
        if let Some(bench) = &mut self.benchmark {
            match event {
                WindowEvent::Occluded(value) => bench.occluded = value,
                WindowEvent::Focused(_) if bench.passive() => return Ok(()),
                WindowEvent::CursorMoved { .. }
                | WindowEvent::CursorLeft { .. }
                | WindowEvent::KeyboardInput { .. }
                | WindowEvent::MouseInput { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::Ime(_) => return Ok(()),
                _ => {}
            }
        }
        let surface = self
            .native
            .as_mut()
            .expect("events are routed by a live window ID");
        #[cfg(feature = "text-widgets")]
        let was_redraw = matches!(event, WindowEvent::RedrawRequested);
        let input = match event {
            WindowEvent::Resized(size) => {
                if size.width == 0 || size.height == 0 {
                    self.damage.invalidate();
                }
                surface.window().request_redraw();
                None
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                self.damage.invalidate();
                surface.window().request_redraw();
                None
            }
            WindowEvent::RedrawRequested => {
                self.present()?;
                None
            }
            WindowEvent::Occluded(value) => {
                if surface.set_occluded(value) {
                    self.damage.invalidate();
                    self.painted_scale = None;
                    if !value {
                        surface.window().request_redraw();
                    }
                }
                #[cfg(feature = "widgets")]
                if let Some(state) = &mut self.widgets {
                    state.occluded = value;
                }
                None
            }
            WindowEvent::Focused(focused) => {
                if !focused {
                    self.modifiers = ModifiersState::empty();
                }
                Some(Input::WindowFocused { focused })
            }
            WindowEvent::CursorMoved { position, .. }
                if position.x.is_finite() && position.y.is_finite() =>
            {
                Some(Input::PointerMoved {
                    position: PointPx {
                        x: position.x.floor() as i32,
                        y: position.y.floor() as i32,
                    },
                })
            }
            WindowEvent::CursorLeft { .. } => Some(Input::PointerLeft),
            WindowEvent::MouseInput { state, button, .. } => {
                let button = match button {
                    MouseButton::Left => PointerButton::Primary,
                    MouseButton::Right => PointerButton::Secondary,
                    MouseButton::Middle => PointerButton::Middle,
                    _ => return Ok(()),
                };
                Some(Input::PointerButton {
                    button,
                    phase: phase(state),
                })
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let unit = 32. * surface.window().scale_factor();
                let (x, y) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (f64::from(x) * unit, f64::from(y) * unit),
                    MouseScrollDelta::PixelDelta(p) => (p.x, p.y),
                };
                let round = |v: f64| {
                    if v == 0. || !v.is_finite() {
                        0
                    } else {
                        (-v).round().abs().max(1.).copysign(-v) as i32
                    }
                };
                Some(Input::Scroll {
                    delta_x_px: round(x),
                    delta_y_px: round(y),
                })
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers.state();
                None
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => {
                #[cfg(feature = "widgets")]
                {
                    let shortcut = command_key(&event, self.modifiers);
                    self.keyboard_input(
                        event.logical_key,
                        event.text.as_deref(),
                        event.state,
                        event.repeat,
                        shortcut,
                        clipboard,
                    )
                }
                #[cfg(not(feature = "widgets"))]
                normalize_key(event.logical_key, self.modifiers, event.repeat).map(|key| {
                    Input::Key {
                        key,
                        phase: phase(event.state),
                    }
                })
            }
            #[cfg(feature = "text-widgets")]
            WindowEvent::Ime(event) => {
                self.editor_ime(event);
                None
            }
            #[cfg(feature = "desktop-services")]
            WindowEvent::HoveredFile(path) => {
                self.file_event = Some(FileEvent::Hovered(path));
                None
            }
            #[cfg(feature = "desktop-services")]
            WindowEvent::DroppedFile(path) => {
                self.file_event = Some(FileEvent::Dropped(path));
                None
            }
            #[cfg(feature = "desktop-services")]
            WindowEvent::HoveredFileCancelled => {
                self.file_event = Some(FileEvent::HoverEnded);
                None
            }
            _ => None,
        };
        if let Some(input) = input {
            self.apply_input(input)?;
        }
        #[cfg(feature = "text-widgets")]
        {
            self.sync_text_focus();
            if was_redraw || self.model.scene.has_damage() {
                self.update_ime_anchor();
            }
            if self.frame_pending() {
                self.native
                    .as_ref()
                    .expect("live window")
                    .window()
                    .request_redraw();
            }
        }
        Ok(())
    }

    #[cfg(feature = "widgets")]
    pub(super) fn keyboard_input(
        &mut self,
        key: NativeKey,
        text: Option<&str>,
        state: ElementState,
        repeat: bool,
        shortcut: Option<crate::input::Shortcut>,
        clipboard: bool,
    ) -> Option<Input> {
        #[cfg(not(feature = "text-widgets"))]
        let _ = (text, clipboard);
        #[cfg(feature = "text-widgets")]
        if self.editor_key(&key, text, state, repeat, shortcut, clipboard) {
            return None;
        }
        if let Some(shortcut) = shortcut {
            return (state == ElementState::Pressed && !repeat).then_some(Input::Key {
                key: Key::Command(shortcut),
                phase: Phase::Pressed,
            });
        }
        normalize_key(key, self.modifiers, repeat).map(|key| Input::Key {
            key,
            phase: phase(state),
        })
    }

    pub(super) fn apply_input(&mut self, input: Input) -> Result<(), SceneAppError> {
        #[cfg(feature = "widgets")]
        let scale = self
            .native
            .as_ref()
            .map_or(1., |surface| surface.window().scale_factor());
        let redraw = dispatch_input(
            &mut self.model.scene,
            &mut self.input,
            #[cfg(feature = "widgets")]
            self.widgets.as_mut(),
            input,
            #[cfg(feature = "widgets")]
            scale,
            #[cfg(feature = "text-widgets")]
            self.modifiers.shift_key(),
        )?;
        #[cfg(feature = "widgets")]
        let redraw = {
            self.reconcile_model_input();
            redraw || self.frame_pending()
        };
        if redraw && let Some(surface) = &self.native {
            surface.window().request_redraw();
        }
        Ok(())
    }
}

// Shared by winit and the native experiment; neither function owns a window.
pub(super) fn dispatch_input(
    scene: &mut Scene,
    input_state: &mut InputState,
    #[cfg(feature = "widgets")] mut widgets: Option<&mut WidgetPanel>,
    input: Input,
    #[cfg(feature = "widgets")] scale: f64,
    #[cfg(feature = "text-widgets")] extend: bool,
) -> Result<bool, SceneAppError> {
    #[cfg(feature = "widgets")]
    if input_state.focused()
        && let Input::Key {
            key: Key::Tab(direction),
            phase: Phase::Pressed,
        } = input
        && let Some(state) = &mut widgets
        && state
            .widgets
            .picker_popup_tab(scene, direction, scale)
            .map_err(SceneAppError::Widget)?
    {
        return Ok(true);
    }
    #[cfg(feature = "widgets")]
    let routing = input_state.apply_with_hits(
        scene,
        input,
        |scene, node| {
            widgets
                .as_ref()
                .is_none_or(|state| state.widgets.accepts_input_owner(scene, node))
        },
        |fill, point| {
            widgets
                .as_ref()
                .is_none_or(|state| state.widgets.custom_hit(fill, point, scale))
        },
    );
    #[cfg(not(feature = "widgets"))]
    let routing = input_state.apply(scene, input);
    let redraw = routing.focus_changed;
    #[cfg(feature = "widgets")]
    let redraw = if let Some(state) = widgets {
        #[cfg(all(feature = "text-widgets", feature = "desktop-services"))]
        if matches!(input, Input::WindowFocused { focused: false }) {
            state.cut = None;
        }
        if input_state.focused() || matches!(input, Input::WindowFocused { .. }) {
            let pointer = input_state.pointer();
            #[cfg(feature = "text-widgets")]
            let input = state.editor_wheel(scene, input, routing.target, scale);
            if let Some(message) = state
                .widgets
                .dispatch(scene, input, routing, pointer, scale)
                .map_err(SceneAppError::Widget)?
            {
                // A native dispatch batch can contain a press and its quiet
                // release before the application drains the semantic event.
                state.pending = Some(message);
            }
            #[cfg(feature = "text-widgets")]
            state.editor_pointer(scene, input, routing, pointer, scale, extend);
        } else {
            state.pending = None;
        }
        redraw || scene.has_damage()
    } else {
        redraw
    };
    Ok(redraw)
}

fn phase(state: ElementState) -> Phase {
    match state {
        ElementState::Pressed => Phase::Pressed,
        ElementState::Released => Phase::Released,
    }
}

#[cfg(feature = "widgets")]
fn command_key(
    event: &winit::event::KeyEvent,
    modifiers: ModifiersState,
) -> Option<crate::input::Shortcut> {
    use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
    let primary = if cfg!(target_os = "macos") {
        modifiers.super_key() && !modifiers.control_key()
    } else {
        modifiers.control_key() && !modifiers.super_key()
    };
    if !primary || modifiers.alt_key() {
        return None;
    }
    let NativeKey::Character(letter) = event.key_without_modifiers() else {
        return None;
    };
    if letter.len() != 1 {
        return None;
    }
    crate::input::Shortcut::new(char::from(letter.as_bytes()[0]), modifiers.shift_key())
}

pub(super) fn normalize_key(
    key: NativeKey,
    modifiers: ModifiersState,
    repeat: bool,
) -> Option<Key> {
    Some(match key {
        NativeKey::Named(NamedKey::Tab)
            if !modifiers.control_key() && !modifiers.super_key() && !modifiers.alt_key() =>
        {
            Key::Tab(if modifiers.shift_key() {
                FocusDirection::Backward
            } else {
                FocusDirection::Forward
            })
        }
        NativeKey::Named(NamedKey::Enter) if !repeat => Key::Enter,
        NativeKey::Named(NamedKey::Escape) => Key::Escape,
        NativeKey::Named(NamedKey::F1) => Key::Help,
        NativeKey::Named(NamedKey::ContextMenu) => Key::Context,
        NativeKey::Named(NamedKey::F10) if modifiers.shift_key() => Key::Context,
        // Space arms activation on the physical press, not on an auto-repeat
        // that might arrive after a table header or other focus has changed.
        NativeKey::Named(NamedKey::Space) if !repeat => Key::Space,
        NativeKey::Named(NamedKey::Backspace) => Key::Backspace,
        NativeKey::Named(NamedKey::Delete) => Key::Delete,
        NativeKey::Named(NamedKey::Home) => Key::Home,
        NativeKey::Named(NamedKey::End) => Key::End,
        NativeKey::Named(NamedKey::ArrowLeft) => Key::Left,
        NativeKey::Named(NamedKey::ArrowRight) => Key::Right,
        NativeKey::Named(NamedKey::ArrowUp | NamedKey::ArrowDown)
            if modifiers == ModifiersState::ALT =>
        {
            if matches!(key, NativeKey::Named(NamedKey::ArrowUp)) {
                Key::MoveUp
            } else {
                Key::MoveDown
            }
        }
        NativeKey::Named(NamedKey::ArrowUp) => Key::Up,
        NativeKey::Named(NamedKey::ArrowDown) => Key::Down,
        NativeKey::Character(ref text) if text == "+" || text == "=" => Key::ZoomIn,
        NativeKey::Character(ref text) if text == "-" => Key::ZoomOut,
        _ => return None,
    })
}
