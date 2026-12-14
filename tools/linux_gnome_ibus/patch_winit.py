"""Stage an experimental text-input-v3 extension into a disposable winit copy."""

import argparse
from pathlib import Path


class Patch:
    def __init__(self, root):
        self.root = root
        self.files = {}

    def replace(self, name, old, new):
        path = self.root / "src" / name
        content = self.files.get(path)
        if content is None:
            content = path.read_text(encoding="utf-8")
        if content.count(old) != 1:
            raise ValueError(f"unexpected winit source: {name}: {old[:100]!r}")
        self.files[path] = content.replace(old, new, 1)

    def write(self):
        for path, content in self.files.items():
            path.write_text(content, encoding="utf-8")


def stage(root):
    if not (root.parent / ".pixelui-ime-experiment").is_file():
        raise ValueError("copy winit 0.30.13 into a disposable directory with .pixelui-ime-experiment first")
    p = Patch(root)
    p.replace("event.rs", "    Commit(String),\n", '''    Commit(String),

    /// Experimental atomic batch from the existing text-input-v3 object.
    #[cfg(wayland_platform)]
    WaylandBatch {
        /// Application's context token; validate again before changing the editor.
        token: u64,
        /// Compositor's last observed text-input commit count.
        serial: u32,
        /// UTF-8 byte counts before/after the advertised committed selection.
        delete: (u32, u32),
        /// The replacement string, if any.
        commit: Option<String>,
        /// The next mark and its UTF-8 cursor range (empty means clear).
        preedit: (String, Option<(usize, usize)>),
    },
''')
    wayland = "platform/wayland.rs"
    method = '''    /// Advertise checked UTF-8 surrounding text on the active Wayland input.
    /// A successful call opts in to atomic `Ime::WaylandBatch` delivery.
    fn set_ime_surrounding(&self, text: &str, cursor: i32, anchor: i32, token: u64) -> bool'''
    p.replace(wayland, "    fn xdg_toplevel(&self) -> Option<NonNull<c_void>>;", method + ";\n\n    fn xdg_toplevel(&self) -> Option<NonNull<c_void>>;")
    p.replace(wayland, '''    /// Returns `xdg_toplevel` of the window or [`None`] if the window is X11 window.
    /// Advertise''', "    /// Advertise")
    p.replace(wayland, "    fn xdg_toplevel(&self) -> Option<NonNull<c_void>>;", "    /// Returns `xdg_toplevel` of the window or [`None`] if the window is X11 window.\n    fn xdg_toplevel(&self) -> Option<NonNull<c_void>>;")
    p.replace(wayland, "impl WindowExtWayland for Window {\n", '''impl WindowExtWayland for Window {
    fn set_ime_surrounding(&self, text: &str, cursor: i32, anchor: i32, token: u64) -> bool {
        if text.len() > 4000 || text.contains('\\0')
            || ![cursor, anchor].into_iter().all(|index| {
                usize::try_from(index).is_ok_and(|offset| text.is_char_boundary(offset))
            })
        {
            return false;
        }
        match &self.window {
            #[cfg(x11_platform)]
            crate::platform_impl::Window::X(_) => false,
            crate::platform_impl::Window::Wayland(window) => {
                window.set_ime_surrounding(text, cursor, anchor, token)
            },
        }
    }

''')
    backend = "platform_impl/linux/wayland/"
    p.replace(backend + "window/mod.rs", "    pub fn set_ime_cursor_area(&self, position: Position, size: Size) {", '''    pub fn set_ime_surrounding(&self, text: &str, cursor: i32, anchor: i32, token: u64) -> bool {
        self.window_state.lock().unwrap().set_ime_surrounding(text, cursor, anchor, token)
    }

    pub fn set_ime_cursor_area(&self, position: Position, size: Size) {''')
    window = backend + "window/state.rs"
    p.replace(window, "    ime_purpose: ImePurpose,\n", "    ime_purpose: ImePurpose,\n    ime_context: Option<(String, i32, i32, u64)>,\n")
    p.replace(window, "            ime_purpose: ImePurpose::Normal,\n", "            ime_purpose: ImePurpose::Normal,\n            ime_context: None,\n")
    p.replace(window, "        self.ime_allowed = allowed;\n", "        self.ime_allowed = allowed;\n        if !allowed { self.ime_context = None; }\n")
    p.replace(window, '''            text_input.commit();
        }

        applied''', '''            text_input.commit_transition(allowed, self.ime_context());
        }

        applied''')
    p.replace(window, '''            text_input.set_cursor_rectangle(x, y, width, height);
            text_input.commit();''', '''            text_input.set_cursor_rectangle(x, y, width, height);
            text_input.commit_tracked();''')
    p.replace(window, "        self.ime_purpose = purpose;\n", "        self.ime_purpose = purpose;\n        if purpose == ImePurpose::Password { self.ime_context = None; }\n")
    p.replace(window, '''            text_input.set_content_type_by_purpose(purpose);
            text_input.commit();''', '''            if purpose == ImePurpose::Password {
                text_input.reset_batch(true);
            }
            text_input.set_content_type_by_purpose(purpose);
            text_input.commit_tracked();''')
    p.replace(window, "    /// Set the IME position.\n", '''    pub fn set_ime_surrounding(&mut self, text: &str, cursor: i32, anchor: i32, token: u64) -> bool {
        if self.ime_purpose == ImePurpose::Password {
            return false;
        }
        self.ime_context = Some((text.into(), cursor, anchor, token));
        if self.ime_allowed {
            for text_input in &self.text_inputs {
                text_input.commit_surrounding(text, cursor, anchor, token);
            }
        }
        true
    }

    pub fn ime_context(&self) -> Option<(&str, i32, i32, u64)> {
        self.ime_context.as_ref().map(|(text, cursor, anchor, token)| (text.as_str(), *cursor, *anchor, *token))
    }

    /// Set the IME position.
''')
    seat = backend + "seat/text_input/mod.rs"
    # Enter/leave must not hold data while taking a WindowState lock: Window
    # setters take WindowState first and then touch the proxy's tracking data.
    p.replace(seat, "        let mut text_input_data = data.inner.lock().unwrap();\n", "")
    p.replace(seat, "                text_input_data.surface = Some(surface);", '''                {
                    let mut inner = data.inner.lock().unwrap();
                    inner.reset(true);
                    inner.surface = Some(surface);
                }''')
    p.replace(seat, "                    text_input.commit();", "                    text_input.commit_transition(true, window.ime_context());")
    p.replace(seat, "                text_input_data.surface = None;", '''                {
                    let mut inner = data.inner.lock().unwrap();
                    inner.surface = None;
                    inner.reset(true);
                }''')
    p.replace(seat, "                text_input.commit();", "                text_input.commit_transition(false, None);")
    p.replace(seat, "                text_input_data.pending_preedit = Some(Preedit { text, cursor_begin, cursor_end })", "                data.inner.lock().unwrap().pending_preedit = Some(Preedit { text, cursor_begin, cursor_end })")
    p.replace(seat, "                text_input_data.pending_preedit = None;\n                text_input_data.pending_commit = text;", '''                let mut inner = data.inner.lock().unwrap();
                if !inner.opted_in {
                    inner.pending_preedit = None;
                }
                inner.pending_commit = text;''')
    p.replace(seat, "            TextInputEvent::Done { .. } => {", '''            TextInputEvent::Done { serial } => {
                let mut text_input_data = data.inner.lock().unwrap();
                let delete = std::mem::take(&mut text_input_data.delete);''')
    p.replace(seat, "                    None => return,\n                };\n\n                // Clear preedit", '''                    None => {
                        text_input_data.reset(false);
                        return;
                    },
                };
                if !text_input_data.active_at(serial) {
                    text_input_data.pending_commit = None;
                    text_input_data.pending_preedit = None;
                    return;
                }
                if text_input_data.opted_in || delete != (0, 0) {
                    let commit = text_input_data.pending_commit.take();
                    let preedit = text_input_data.pending_preedit.take().map_or_else(
                        || (String::new(), None),
                        |Preedit { text, cursor_begin, cursor_end }| {
                            (text, cursor_begin.map(|b| (b, cursor_end.unwrap_or(b))))
                        },
                    );
                    if let Some(token) = text_input_data.token_for(serial) {
                        if commit.is_some() || delete != (0, 0) || !preedit.0.is_empty()
                            || std::mem::take(&mut text_input_data.marked)
                        {
                            text_input_data.marked = !preedit.0.is_empty();
                            state.events_sink.push_window_event(
                                WindowEvent::Ime(Ime::WaylandBatch { token, serial, delete, commit, preedit }),
                                window_id,
                            );
                        }
                    }
                    return;
                }

                // Clear preedit''')
    p.replace(seat, '''            TextInputEvent::DeleteSurroundingText { .. } => {
                // Not handled.
            },''', '''            TextInputEvent::DeleteSurroundingText { before_length, after_length } => {
                data.inner.lock().unwrap().delete = (before_length, after_length);
            },''')
    p.replace(seat, "pub trait ZwpTextInputV3Ext {\n", '''pub trait ZwpTextInputV3Ext {
    fn reset_batch(&self, new_surface: bool);
    fn commit_transition(&self, enabled: bool, context: Option<(&str, i32, i32, u64)>);
    fn commit_tracked(&self);
    fn commit_surrounding(&self, text: &str, cursor: i32, anchor: i32, token: u64);
''')
    p.replace(seat, "impl ZwpTextInputV3Ext for ZwpTextInputV3 {\n", '''impl ZwpTextInputV3Ext for ZwpTextInputV3 {
    fn reset_batch(&self, new_surface: bool) {
        self.data::<TextInputData>().unwrap().inner.lock().unwrap().reset(new_surface);
    }

    fn commit_transition(&self, enabled: bool, context: Option<(&str, i32, i32, u64)>) {
        let mut inner = self.data::<TextInputData>().unwrap().inner.lock().unwrap();
        inner.reset(true);
        inner.serial = inner.serial.wrapping_add(1);
        inner.activation = enabled.then_some(inner.serial);
        if let (true, Some((text, cursor, anchor, token))) = (enabled, context) {
            inner.opted_in = true;
            inner.grant = Some((inner.serial, token));
            self.set_surrounding_text(text.into(), cursor, anchor);
        }
        self.commit();
    }

    fn commit_tracked(&self) {
        let mut inner = self.data::<TextInputData>().unwrap().inner.lock().unwrap();
        inner.serial = inner.serial.wrapping_add(1);
        self.commit();
    }

    fn commit_surrounding(&self, text: &str, cursor: i32, anchor: i32, token: u64) {
        let mut inner = self.data::<TextInputData>().unwrap().inner.lock().unwrap();
        inner.opted_in = true;
        inner.serial = inner.serial.wrapping_add(1);
        inner.grant = Some((inner.serial, token));
        self.set_surrounding_text(text.into(), cursor, anchor);
        self.commit();
    }

''')
    p.replace(seat, "pub struct TextInputDataInner {\n", '''pub struct TextInputDataInner {
    serial: u32,
    activation: Option<u32>,
    grant: Option<(u32, u64)>,
    opted_in: bool,
    marked: bool,
    delete: (u32, u32),
''')
    p.replace(seat, "/// The state of the preedit.\n", '''impl TextInputDataInner {
    fn reset(&mut self, new_surface: bool) {
        self.grant = None;
        self.marked = false;
        self.delete = (0, 0);
        self.pending_commit = None;
        self.pending_preedit = None;
        if new_surface {
            self.opted_in = false;
        }
    }

    fn active_at(&self, serial: u32) -> bool {
        self.activation.is_some_and(|first| self.contains_serial(first, serial))
    }

    fn token_for(&self, serial: u32) -> Option<u64> {
        let (first, token) = self.grant?;
        self.contains_serial(first, serial).then_some(token)
    }

    fn contains_serial(&self, first: u32, serial: u32) -> bool {
        let span = self.serial.wrapping_sub(first);
        span < (1 << 31) && serial.wrapping_sub(first) <= span
    }
}

/// The state of the preedit.
''')
    p.write()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="disposable copy of winit 0.30.13")
    stage(parser.parse_args().source)
