//! Wayland protocol callbacks for the retained shell state.

use super::*;

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _q: &QueueHandle<Self>,
    ) {
        #[cfg(feature = "gallery-probe")]
        {
            if let Some(deferred) = &mut state.deferred {
                let registry = registry.clone();
                deferred.push(Box::new(move |state, _, q| {
                    state.forward_registry(&registry, event, q)
                }));
                return;
            }
            state.forward_registry(registry, event, _q);
        }
        #[cfg(not(feature = "gallery-probe"))]
        let _ = (state, registry, event);
    }
}

#[cfg(feature = "text-v3-probe")]
delegate_noop!(State: ignore zwp_text_input_manager_v3::ZwpTextInputManagerV3);

#[cfg(feature = "text-v3-probe")]
impl Dispatch<zwp_text_input_v3::ZwpTextInputV3, ()> for State {
    fn event(
        state: &mut Self,
        _input: &zwp_text_input_v3::ZwpTextInputV3,
        event: zwp_text_input_v3::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        #[cfg(feature = "gallery-probe")]
        let Some(event) = state.defer_event(_input, event, ()) else {
            return;
        };
        let owner = match &event {
            zwp_text_input_v3::Event::Enter { surface }
            | zwp_text_input_v3::Event::Leave { surface } => state.surface_owner(surface),
            _ => None,
        };
        #[cfg(feature = "widget-probe")]
        if state.failure.is_ok()
            && let Some(ime) = state.widget_ime.as_mut()
        {
            let id = if matches!(
                event,
                zwp_text_input_v3::Event::Enter { .. } | zwp_text_input_v3::Event::Leave { .. }
            ) {
                owner
            } else {
                ime.entered()
            };
            let window = id.and_then(|id| state.windows.get_mut(id));
            #[cfg(feature = "gallery-fractional-probe")]
            ime.set_viewport_axes(window.as_deref().and_then(Toplevel::viewport_axes));
            let frame = window.and_then(|window| window.frame.widget_mut());
            state.failure = ime.event(event, id, frame);
            #[cfg(feature = "shell-fixtures")]
            return;
        }
        #[cfg(feature = "shell-fixtures")]
        if state.failure.is_ok()
            && let Some(ime) = state.ime.as_mut()
        {
            state.failure = ime.event(event, owner);
        }
    }
}
delegate_noop!(State: ignore wl_compositor::WlCompositor);
delegate_noop!(State: ignore wl_shm::WlShm);

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for State {
    fn event(
        state: &mut Self,
        shell: &xdg_wm_base::XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event
            && state.failure.is_ok()
        {
            state.failure = requests::pong(shell, serial);
        }
    }
}
impl Dispatch<xdg_surface::XdgSurface, usize> for State {
    fn event(
        state: &mut Self,
        xdg: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        owner: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        #[cfg(feature = "gallery-probe")]
        let Some(event) = state.defer_event(xdg, event, *owner) else {
            return;
        };
        if let xdg_surface::Event::Configure { serial } = event
            && state.failure.is_ok()
            && let Some(window) = state.windows.get_mut(*owner)
        {
            if let Err(error) = requests::acknowledge(xdg, serial) {
                state.failure = Err(error);
                return;
            }
            window.configured = true;
            window.logical = window.pending_logical;
        }
    }
}
impl Dispatch<xdg_toplevel::XdgToplevel, usize> for State {
    fn event(
        state: &mut Self,
        _toplevel: &xdg_toplevel::XdgToplevel,
        event: xdg_toplevel::Event,
        owner: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        #[cfg(feature = "gallery-probe")]
        let Some(event) = state.defer_event(_toplevel, event, *owner) else {
            return;
        };
        let Some(window) = state.windows.get_mut(*owner) else {
            return;
        };
        match event {
            xdg_toplevel::Event::Configure { width, height, .. } if width >= 0 && height >= 0 => {
                if width != 0 {
                    window.pending_logical.0 = width;
                }
                if height != 0 {
                    window.pending_logical.1 = height;
                }
            }
            xdg_toplevel::Event::Close => state.close(*owner),
            _ => (),
        }
    }
}
impl Dispatch<wl_surface::WlSurface, usize> for State {
    fn event(
        state: &mut Self,
        _surface: &wl_surface::WlSurface,
        event: wl_surface::Event,
        owner: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        #[cfg(feature = "gallery-probe")]
        let Some(event) = state.defer_event(_surface, event, *owner) else {
            return;
        };
        let (output, inside) = match event {
            wl_surface::Event::Enter { output } => (output, true),
            wl_surface::Event::Leave { output } => (output, false),
            _ => return,
        };
        if let Some(window) = state.windows.get_mut(*owner) {
            let id = output.id();
            if inside && !window.outputs.contains(&id) {
                window.outputs.push(id);
            } else if !inside {
                window.outputs.retain(|known| *known != id);
            }
        }
    }
}
impl Dispatch<wl_output::WlOutput, ()> for State {
    fn event(
        state: &mut Self,
        output: &wl_output::WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        #[cfg(feature = "gallery-probe")]
        let Some(event) = state.defer_event(output, event, ()) else {
            return;
        };
        let Some(entry) = state
            .outputs
            .iter_mut()
            .find(|known| known.proxy.id() == output.id())
        else {
            return;
        };
        match event {
            wl_output::Event::Scale { factor } => entry.pending = factor.max(1),
            wl_output::Event::Done => entry.scale = entry.pending,
            _ => (),
        }
    }
}
impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(
        state: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        #[cfg(feature = "gallery-probe")]
        let Some(event) = state.defer_event(seat, event, ()) else {
            return;
        };
        let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(caps),
        } = event
        else {
            return;
        };
        if caps.contains(wl_seat::Capability::Pointer) {
            if state.pointer.is_none() {
                state.pointer = Some(seat.get_pointer(q, ()));
            }
        } else if let Some(pointer) = state.pointer.take() {
            pointer.release();
            state.set_pointer_window(None);
        }
        if caps.contains(wl_seat::Capability::Keyboard) {
            if state.keyboard.is_none() {
                state.keyboard = Some(seat.get_keyboard(q, ()));
            }
        } else if let Some(keyboard) = state.keyboard.take() {
            keyboard.release();
            state.keymap = None;
            state.set_keyboard_window(None);
        }
    }
}
impl Dispatch<wl_pointer::WlPointer, ()> for State {
    fn event(
        state: &mut Self,
        pointer: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        #[cfg(feature = "gallery-probe")]
        let Some(event) = state.defer_event(pointer, event, ()) else {
            return;
        };
        if state.pointer.as_ref() != Some(pointer) {
            return;
        }
        match event {
            wl_pointer::Event::Enter {
                surface,
                surface_x,
                surface_y,
                ..
            } => {
                let owner = state.surface_owner(&surface);
                state.set_pointer_window(owner);
                if let Some(id) = owner {
                    state.window_event(id, WindowEvent::Point((surface_x, surface_y)));
                }
            }
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => {
                if let Some(id) = state.pointer_window {
                    state.window_event(id, WindowEvent::Point((surface_x, surface_y)));
                }
            }
            wl_pointer::Event::Leave { surface, .. }
                if state.surface_owner(&surface) == state.pointer_window =>
            {
                state.set_pointer_window(None);
            }
            wl_pointer::Event::Button {
                button: button @ 0x110..=0x112,
                state: WEnum::Value(phase),
                serial: _serial,
                ..
            } => {
                let Some(id) = state.pointer_window else {
                    return;
                };
                let phase = if phase == wl_pointer::ButtonState::Pressed {
                    Phase::Pressed
                } else {
                    Phase::Released
                };
                #[cfg(feature = "gallery-probe")]
                state.record_transfer_input(false, Some(id), Some(_serial));
                state.input(
                    id,
                    Input::PointerButton {
                        button: match button {
                            0x110 => PointerButton::Primary,
                            0x111 => PointerButton::Secondary,
                            _ => PointerButton::Middle,
                        },
                        phase,
                    },
                );
            }
            wl_pointer::Event::Axis {
                axis: WEnum::Value(axis),
                value,
                ..
            } => {
                if let Some(id) = state.pointer_window {
                    state.window_event(id, WindowEvent::Scroll(axis, value));
                }
            }
            _ => (),
        }
    }
}
impl Dispatch<wl_keyboard::WlKeyboard, ()> for State {
    fn event(
        state: &mut Self,
        keyboard: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        #[cfg(feature = "gallery-probe")]
        let Some(event) = state.defer_event(keyboard, event, ()) else {
            return;
        };
        if state.keyboard.as_ref() != Some(keyboard) {
            return;
        }
        match event {
            wl_keyboard::Event::Keymap {
                format: WEnum::Value(wl_keyboard::KeymapFormat::XkbV1),
                fd,
                size,
            } => match Keymap::from_wayland(fd, size) {
                Ok(map) => state.keymap = Some(map),
                Err(error) if state.failure.is_ok() => state.failure = Err(error),
                Err(_) => (),
            },
            wl_keyboard::Event::Keymap { .. } => state.keymap = None,
            wl_keyboard::Event::Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
                ..
            } => {
                if let Some(map) = state.keymap.as_mut() {
                    map.modifiers(mods_depressed, mods_latched, mods_locked, group);
                }
            }
            wl_keyboard::Event::Key {
                key,
                state: WEnum::Value(phase),
                serial: _serial,
                ..
            } => {
                let (Some(id), Some(decoded)) = (
                    state.keyboard_window,
                    state.keymap.as_ref().and_then(|map| map.decode(key)),
                ) else {
                    return;
                };
                #[cfg(feature = "gallery-probe")]
                state.record_transfer_input(true, Some(id), Some(_serial));
                #[cfg(feature = "gallery-probe")]
                if state.gallery.is_some()
                    && phase == wl_keyboard::KeyState::Pressed
                    && let Some(ch) = decoded.printable()
                    && state
                        .windows
                        .get_mut(id)
                        .and_then(|window| window.frame.widget_mut())
                        .is_some_and(|frame| frame.type_character(ch))
                {
                    state.refresh_widget(id);
                    return;
                }
                if let Some(binding) = decoded.binding() {
                    let phase = if phase == wl_keyboard::KeyState::Pressed {
                        Phase::Pressed
                    } else {
                        Phase::Released
                    };
                    let (key, selection) = match binding {
                        KeyBinding::Input(key, selection) => (key, selection),
                        #[cfg(feature = "widget-probe")]
                        KeyBinding::LineEdge { end, extend } => {
                            if phase == Phase::Pressed
                                && let Some(frame) = state
                                    .windows
                                    .get_mut(id)
                                    .and_then(|window| window.frame.widget_mut())
                            {
                                frame.local_text_line_edge(end, extend);
                                state.refresh_widget(id);
                            }
                            return;
                        }
                    };
                    #[cfg(not(feature = "widget-probe"))]
                    let _ = selection;
                    #[cfg(all(feature = "text-v3-probe", feature = "shell-fixtures"))]
                    if phase == Phase::Pressed
                        && let Some(ime) = state.ime.as_mut()
                    {
                        match ime.keyboard(id, key) {
                            Ok(true) => return,
                            Err(error) => {
                                state.failure = Err(error);
                                return;
                            }
                            Ok(false) => (),
                        }
                    }
                    #[cfg(feature = "widget-probe")]
                    if phase == Phase::Pressed
                        && let Some(ime) = state.widget_ime.as_mut()
                        && let Some(frame) = state
                            .windows
                            .get_mut(id)
                            .and_then(|window| window.frame.widget_mut())
                    {
                        match ime.keyboard(id, frame, key) {
                            Ok(true) => return,
                            Ok(false) => (),
                            Err(error) => {
                                state.failure = Err(error);
                                return;
                            }
                        }
                    }
                    #[cfg(feature = "gallery-probe")]
                    if phase == Phase::Pressed
                        && let Key::Command(command) = key
                        && let Some(frame) =
                            state.windows.get_mut(id).and_then(|w| w.frame.widget_mut())
                        && frame.local_text_command(command)
                    {
                        state.refresh_widget(id);
                        return;
                    }
                    #[cfg(feature = "widget-probe")]
                    if phase == Phase::Pressed
                        && let Some(extend) = selection
                        && let Some(frame) =
                            state.windows.get_mut(id).and_then(|w| w.frame.widget_mut())
                        && frame.local_text_navigation(key, extend, false)
                    {
                        state.refresh_widget(id);
                        return;
                    }
                    #[cfg(feature = "shell-fixtures")]
                    if key == Key::Escape && phase == Phase::Pressed {
                        #[cfg(feature = "gallery-probe")]
                        let fixture = state.gallery.is_none();
                        #[cfg(not(feature = "gallery-probe"))]
                        let fixture = true;
                        if fixture {
                            state.close(id);
                            return;
                        }
                    }
                    state.input(id, Input::Key { key, phase });
                }
            }
            wl_keyboard::Event::Enter { surface, .. } => {
                state.set_keyboard_window(state.surface_owner(&surface));
            }
            wl_keyboard::Event::Leave { surface, .. }
                if state.surface_owner(&surface) == state.keyboard_window =>
            {
                state.set_keyboard_window(None);
            }
            _ => (),
        }
    }
}
