"""Connect the winit experiment in a disposable PixelUI checkout, not the product."""

import argparse
from pathlib import Path

from patch_winit import Patch


def stage(root):
    if not (root.parent / ".pixelui-ime-experiment").is_file():
        raise ValueError("use a disposable sibling of the staged winit copy")
    p = Patch(root)
    path = "desktop/text_input.rs"
    p.replace(path, "//! Preview bridge for winit's window-level basic IME events. No surrounding text.", "//! Temporary Linux Wayland surrounding-text experiment.")
    p.replace(path, "    text::{Direction, Edit, Selection, TextMode},", "    text::{ByteRange, Direction, Edit, Revision, Selection, TextMode, VersionedRange},")
    p.replace(path, "#[derive(Default)]\npub(super) struct BasicIme {", '''#[derive(Clone, Copy, PartialEq, Eq)]
struct Context {
    node: NodeId,
    revision: Revision,
    base: usize,
    length: usize,
    selection: Selection,
}

#[derive(Default)]
pub(super) struct BasicIme {
    context: Option<Context>,
    next_token: u64,''')
    p.replace(path, "        self.anchor = None;\n        if self.open {", "        self.anchor = None;\n        self.context = None;\n        if self.open {")
    p.replace(path, "        self.open = false;\n", "        self.open = false;\n        self.context = None;\n")
    p.replace(path, "            window.set_ime_allowed(allow);\n", "            if allow { Self::advertise_ime_context(state, window); }\n            window.set_ime_allowed(allow);\n")
    p.replace(path, "                    window.set_ime_allowed(true);\n", "                    Self::advertise_ime_context(state, window);\n                    window.set_ime_allowed(true);\n")
    p.replace(path, "    pub(super) fn update_ime_anchor(&mut self) {\n", '''    fn advertise_ime_context(state: &mut WidgetPanel, window: &Window) {
        use winit::platform::wayland::WindowExtWayland;
        if !password_ime_available(window) || state.ime.draining {
            return;
        }
        let Some(node) = state.ime.owner else { return };
        let Some(editor) = state.widgets.text_editor(node) else { return };
        let Ok(snapshot) = editor.surrounding_snapshot(4000) else {
            state.ime.context = None;
            return;
        };
        let selection = editor.selection();
        let context = Context {
            node, revision: snapshot.revision, base: snapshot.base,
            length: snapshot.text.len(), selection,
        };
        if state.ime.context == Some(context) {
            return;
        }
        state.ime.context = None;
        let Some(token) = state.ime.next_token.checked_add(1) else { return };
        state.ime.next_token = token;
        if window.set_ime_surrounding(
            snapshot.text, (selection.caret - snapshot.base) as i32,
            (selection.anchor - snapshot.base) as i32, token,
        ) {
            state.ime.context = Some(context);
        }
    }

    pub(super) fn update_ime_anchor(&mut self) {
        if let (Some(state), Some(surface)) = (&mut self.widgets, &self.native) {
            Self::advertise_ime_context(state, surface.window());
        }
''')
    p.replace(path, '''            Ime::Commit(value) => {
                if let Some(node) = state.ime.recipient() {
                    state.commit_text(scene, node, &value);
                }
            }
        }
    }''', '''            Ime::Commit(value) => {
                if let Some(node) = state.ime.recipient() {
                    state.commit_text(scene, node, &value);
                }
            }
            Ime::WaylandBatch { token, serial: _, delete, commit, preedit } => {
                state.wayland_batch(scene, token, delete, commit.as_deref(), (&preedit.0, preedit.1));
            }
        }
        if let Some(surface) = &self.native {
            Self::advertise_ime_context(state, surface.window());
        }
    }''')
    p.replace(path, "    pub(super) fn mark_text(\n", '''    fn wayland_batch(
        &mut self, scene: &mut Scene, token: u64, delete: (u32, u32), commit: Option<&str>,
        (mark, caret): (&str, Option<(usize, usize)>),
    ) {
        let Some(context) = self.ime.context else { return };
        let node = context.node;
        if self.ime.next_token != token || self.ime.recipient() != Some(node) {
            return;
        }
        let Some(field) = self.widgets.text_field_mut(node) else { return };
        if field.editor().revision() != context.revision {
            return;
        }
        if delete != (0, 0) || commit.is_some() {
            let selected = context.selection.range();
            let Some(start) = selected.start.checked_sub(delete.0 as usize) else { return };
            let Some(end) = selected.end.checked_add(delete.1 as usize) else { return };
            if start < context.base || end > context.base + context.length {
                return;
            }
            let range = VersionedRange { revision: context.revision, range: ByteRange { start, end } };
            let before = field.editor().last_document_edit();
            if field.commit_versioned(commit.unwrap_or(\"\"), range).is_err() {
                // Never accept the insert part of an invalid delete/commit batch.
                return;
            }
            self.edited(scene, node, before);
        }
        self.mark_text(scene, node, mark, caret);
    }

    pub(super) fn mark_text(
''')
    p.replace("widgets/text_field.rs", '''    #[cfg(all(target_os = "linux", feature = "linux-native-shell-experiment"))]
    pub(crate) fn commit_versioned''', "    pub(crate) fn commit_versioned")
    p.write()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="disposable Linux-only PixelUI copy")
    stage(parser.parse_args().source)
