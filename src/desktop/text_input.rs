//! Preview bridge for winit's window-level basic IME events. No surrounding text.

use super::*;
use crate::{
    input::{Routing, Shortcut},
    scene::NodeId,
    text::{Direction, Edit, Selection, TextMode},
    widgets::TextMotion,
};
use winit::{
    dpi::{PhysicalPosition, PhysicalSize},
    event::Ime,
    window::{ImePurpose, Window},
};

#[derive(Default)]
pub(super) struct BasicIme {
    owner: Option<NodeId>,
    wanted: Option<NodeId>,
    open: bool,
    draining: bool,
    anchor: Option<RectPx>,
    drag: Option<(NodeId, u64)>,
    generation: Option<u64>,
    #[cfg(feature = "desktop-services")]
    pub(super) clipboard: Option<(NodeId, crate::text::ClipboardAction)>,
}

impl BasicIme {
    fn focus(&mut self, target: Option<NodeId>) -> Option<bool> {
        self.wanted = target;
        if self.draining || self.owner == target {
            return None;
        }
        self.anchor = None;
        if self.open {
            self.draining = true;
            self.owner = None;
            return Some(false);
        }
        let previously_allowed = self.owner.is_some();
        self.owner = target;
        (previously_allowed != target.is_some()).then_some(target.is_some())
    }

    fn disabled(&mut self) -> bool {
        self.open = false;
        if !std::mem::take(&mut self.draining) {
            return false;
        }
        self.owner = self.wanted;
        self.anchor = None;
        self.owner.is_some()
    }

    fn recipient(&self) -> Option<NodeId> {
        self.owner.filter(|_| self.open && !self.draining)
    }
}

impl WidgetPanel {
    /// Physical content coordinates; the platform adapter alone converts units.
    fn candidate_anchor(&mut self, scene: &Scene, scale: f64) -> Option<RectPx> {
        let owner = self.ime.owner?;
        self.anchor_for(scene, owner, scale)
    }

    pub(super) fn anchor_for(
        &mut self,
        scene: &Scene,
        owner: NodeId,
        scale: f64,
    ) -> Option<RectPx> {
        let bounds = scene.widget_bounds(owner)?;
        let clip = scene.widget_clip(owner)?;
        let theme = self.widgets.text_theme(owner);
        let field = self.widgets.text_field_mut(owner)?;
        self.text
            .get_or_insert_with(TextPainter::new)
            .editor_anchor(field, bounds, clip, theme, scale)
    }
}

fn password_ime_available(window: &Window) -> bool {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    // winit currently implements the password purpose only on native Wayland.
    matches!(
        window.window_handle().map(|handle| handle.as_raw()),
        Ok(RawWindowHandle::Wayland(_))
    )
}

fn set_ime_purpose(window: &Window, widgets: &Widgets, owner: Option<NodeId>) {
    if let Some(field) = owner.and_then(|node| widgets.text_field(node)) {
        window.set_ime_purpose(if field.is_password() {
            ImePurpose::Password
        } else {
            ImePurpose::Normal
        });
    }
}

impl Panel {
    pub(super) fn sync_text_focus(&mut self) {
        let Some(state) = &mut self.widgets else {
            return;
        };
        let window = self
            .native
            .as_ref()
            .map(|surface| surface.window().as_ref());
        let scene = &mut self.model.scene;
        let target = scene.focus().filter(|&node| {
            self.input.focused()
                && state.widgets.text_field(node).is_some_and(|field| {
                    !field.is_password() || window.is_some_and(password_ime_available)
                })
                && scene.widget_clip(node).is_some()
        });
        let generation = target.map(|_| scene.focus_version());
        let reentered = state.ime.owner == target
            && target.is_some()
            && state.ime.generation.is_some()
            && state.ime.generation != generation;
        if (state.ime.owner != target || reentered)
            && let Some(old) = state.ime.owner
        {
            state.cancel_text(scene, old);
        }
        let old_owner = state.ime.owner;
        let leaving = if reentered {
            state.ime.focus(None)
        } else {
            None
        };
        let allowed = state.ime.focus(target).or(leaving);
        state.ime.generation = generation;
        let Some(window) = window else {
            return;
        };
        if state.ime.owner != old_owner {
            set_ime_purpose(window, &state.widgets, state.ime.owner);
        }
        if let Some(allow) = allowed {
            window.set_ime_allowed(allow);
        }
    }

    pub(super) fn update_ime_anchor(&mut self) {
        let (Some(state), Some(surface)) = (&mut self.widgets, &self.native) else {
            return;
        };
        let window = surface.window();
        let anchor = state.candidate_anchor(&self.model.scene, window.scale_factor());
        if anchor != state.ime.anchor {
            state.ime.anchor = anchor;
            if let Some(area) = anchor {
                // winit accepts physical client pixels and performs the backend conversion.
                window.set_ime_cursor_area(
                    PhysicalPosition::new(area.left, area.top),
                    PhysicalSize::new(
                        area.right.abs_diff(area.left),
                        area.bottom.abs_diff(area.top),
                    ),
                );
            }
        }
    }

    pub(super) fn editor_ime(&mut self, event: Ime) {
        self.sync_text_focus();
        let Some(state) = &mut self.widgets else {
            return;
        };
        let scene = &mut self.model.scene;
        match event {
            Ime::Disabled => {
                if let Some(node) = state.ime.owner {
                    state.cancel_text(scene, node);
                }
                if state.ime.disabled()
                    && let Some(surface) = &self.native
                {
                    let window = surface.window();
                    set_ime_purpose(window, &state.widgets, state.ime.owner);
                    window.set_ime_allowed(true);
                }
            }
            Ime::Enabled => {
                // Not an attribution token: it is only an enable notification for the window.
                state.ime.open = state.ime.owner.is_some() && !state.ime.draining;
            }
            Ime::Preedit(mark, cursor) => {
                if let Some(node) = state.ime.recipient() {
                    state.mark_text(scene, node, &mark, cursor);
                }
            }
            Ime::Commit(value) => {
                if let Some(node) = state.ime.recipient() {
                    state.commit_text(scene, node, &value);
                }
            }
        }
    }

    pub(super) fn editor_key(
        &mut self,
        key: &NativeKey,
        text: Option<&str>,
        event_state: ElementState,
        repeat: bool,
        shortcut: Option<Shortcut>,
        clipboard: bool,
    ) -> bool {
        if !self.input.focused() {
            return false;
        }
        let scale = self
            .native
            .as_ref()
            .map_or(1., |s| s.window().scale_factor());
        let Some(state) = &mut self.widgets else {
            return false;
        };
        let scene = &mut self.model.scene;
        let Some(node) = scene.focus() else {
            return false;
        };
        let Some(field) = state.widgets.text_field(node) else {
            return false;
        };
        if field.composing() {
            return true;
        }
        let modifiers = self.modifiers;
        let plain = modifiers.is_empty();
        if plain
            && field.suggestions.is_some()
            && matches!(key, NativeKey::Named(NamedKey::ArrowDown))
        {
            return false;
        }
        if plain && matches!(key, NativeKey::Named(NamedKey::Enter)) && field.submit.is_some() {
            return repeat;
        }
        let mode = field.editor().mode();
        let before = field.editor().last_document_edit();
        if plain && event_state == ElementState::Pressed {
            let search_key = match key {
                NativeKey::Named(NamedKey::Enter) => Some(Key::Enter),
                NativeKey::Named(NamedKey::Escape) => Some(Key::Escape),
                NativeKey::Named(NamedKey::ArrowUp) => Some(Key::Up),
                NativeKey::Named(NamedKey::ArrowDown) => Some(Key::Down),
                _ => None,
            };
            if search_key.is_some_and(|key| state.search_key(scene, node, key, repeat)) {
                return true;
            }
        }
        if matches!(key, NativeKey::Named(NamedKey::Tab | NamedKey::Escape)) {
            return false;
        }
        if event_state != ElementState::Pressed {
            return true;
        }
        let extend = modifiers.shift_key();
        let modified = modifiers.super_key() || modifiers.control_key();
        if let Some(command) = shortcut {
            return state.editor_command(scene, node, command, clipboard);
        }
        let mut motion = None;
        let edit = match key {
            NativeKey::Named(NamedKey::Backspace) if !modified => {
                Some(Edit::Delete(Direction::Backward))
            }
            NativeKey::Named(NamedKey::Delete) if !modified => {
                Some(Edit::Delete(Direction::Forward))
            }
            NativeKey::Named(NamedKey::ArrowLeft) if !modified => Some(Edit::Move {
                direction: Direction::Backward,
                extend,
            }),
            NativeKey::Named(NamedKey::ArrowRight) if !modified => Some(Edit::Move {
                direction: Direction::Forward,
                extend,
            }),
            NativeKey::Named(
                key @ (NamedKey::ArrowUp | NamedKey::ArrowDown | NamedKey::Home | NamedKey::End),
            ) if !modified => {
                motion = Some(match key {
                    NamedKey::ArrowUp => TextMotion::Up,
                    NamedKey::ArrowDown => TextMotion::Down,
                    NamedKey::Home => TextMotion::Home,
                    _ => TextMotion::End,
                });
                None
            }
            NativeKey::Named(NamedKey::Enter) if !modified && mode == TextMode::MultiLine => {
                Some(Edit::Insert("\n"))
            }
            NativeKey::Character(_) | NativeKey::Named(NamedKey::Space)
                if !modified
                    || (modifiers.control_key()
                        && modifiers.alt_key()
                        && !modifiers.super_key()) =>
            {
                text.filter(|text| !text.is_empty() && text.chars().all(|ch| !ch.is_control()))
                    .map(Edit::Insert)
            }
            _ => None,
        };
        if let Some(edit) = edit
            && let Some(field) = state.widgets.text_field_mut(node)
        {
            let _ = field.apply(edit);
            state.edited(scene, node, before);
        } else if let Some(motion) = motion {
            state.move_text_caret(scene, node, scale, motion, extend);
        }
        true
    }
}

impl WidgetPanel {
    pub(super) fn composite_editor_key(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        key: Key,
        repeat: bool,
    ) -> bool {
        if (!repeat || matches!(key, Key::Up | Key::Down))
            && let Some(message) = self
                .widgets
                .combo_key(scene, node, key)
                .or_else(|| self.widgets.number_key(scene, node, key))
        {
            if message.is_some() {
                self.pending = message;
            }
            return true;
        }
        false
    }

    pub(super) fn search_key(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        key: Key,
        repeat: bool,
    ) -> bool {
        if self.composite_editor_key(scene, node, key, repeat) {
            return true;
        }
        if matches!(key, Key::Enter | Key::Escape)
            && !repeat
            && let Some(message) = self.widgets.select_query_key(scene, node, key)
        {
            if message.is_some() {
                self.pending = message;
            }
            return true;
        }
        let Some(field) = self
            .widgets
            .text_field_mut(node)
            .filter(|field| field.is_search() && !field.composing())
        else {
            return false;
        };
        match key {
            Key::Enter => {
                if !repeat {
                    self.pending = Some(WidgetMessage::SearchSubmitted { node });
                }
                true
            }
            Key::Escape if repeat => true,
            Key::Escape if !field.editor().text().is_empty() => {
                let before = field.editor().last_document_edit();
                if field.apply(Edit::ReplaceAll("")).is_ok() {
                    self.edited(scene, node, before);
                }
                true
            }
            _ => false,
        }
    }

    // Resolve already-normalized editor shortcuts for both native adapters.
    // Password privacy stays in TextField::clipboard; no command grants IME ownership.
    pub(super) fn editor_command(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        command: Shortcut,
        clipboard: bool,
    ) -> bool {
        #[cfg(not(feature = "desktop-services"))]
        let _ = clipboard;
        let Some(field) = self.widgets.text_field_mut(node) else {
            return false;
        };
        if field.composing() {
            return true;
        }
        let edit = match command.components() {
            (b'A', _) => Edit::Select(Selection {
                anchor: 0,
                caret: field.editor().text().len(),
            }),
            (b'Z', false) => Edit::Undo,
            (b'Z', true) | (b'Y', _) => Edit::Redo,
            (b'C' | b'X', _) if field.is_password() => return true,
            #[cfg(feature = "desktop-services")]
            (letter @ (b'C' | b'X' | b'V'), _) if clipboard => {
                use crate::text::ClipboardAction;
                let action = match letter {
                    b'C' => ClipboardAction::Copy,
                    b'X' => ClipboardAction::Cut,
                    _ => ClipboardAction::Paste,
                };
                self.ime.clipboard = Some((node, action));
                return true;
            }
            _ => return false,
        };
        let before = field.editor().last_document_edit();
        if field.apply(edit).is_ok() {
            self.edited(scene, node, before);
        }
        true
    }

    pub(super) fn move_text_caret(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        scale: f64,
        motion: TextMotion,
        extend: bool,
    ) {
        if let Some(field) = self.widgets.text_field(node)
            && !field.composing()
            && let Some(bounds) = scene.widget_bounds(node)
            && let Some(caret) = self
                .text
                .get_or_insert_with(TextPainter::new)
                .editor_motion(field, bounds, motion, self.widgets.text_theme(node), scale)
            && let Some(field) = self.widgets.text_field_mut(node)
        {
            field.select(caret, extend);
            scene.invalidate_content(node);
        }
    }

    pub(super) fn edited(&mut self, scene: &mut Scene, node: NodeId, before: u64) {
        scene.invalidate_content(node);
        if let Some(editor) = self.widgets.text_editor(node)
            && editor.last_document_edit() != before
        {
            let revision = editor.revision();
            if let Some(message) = self.widgets.text_edit_message(scene, node, revision) {
                self.pending = Some(message);
            }
        }
    }

    pub(super) fn mark_text(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        mark: &str,
        cursor: Option<(usize, usize)>,
    ) {
        if let Some(field) = self.widgets.text_field_mut(node) {
            field.preedit(mark, cursor);
            scene.invalidate_content(node);
        }
    }

    pub(super) fn commit_text(&mut self, scene: &mut Scene, node: NodeId, value: &str) {
        if let Some(field) = self.widgets.text_field_mut(node) {
            let before = field.editor().last_document_edit();
            field.commit(value);
            self.edited(scene, node, before);
        }
    }

    pub(super) fn cancel_text(&mut self, scene: &mut Scene, node: NodeId) -> bool {
        let canceled = self
            .widgets
            .text_field_mut(node)
            .is_some_and(|field| field.cancel());
        if canceled {
            scene.invalidate_content(node);
        }
        canceled
    }

    pub(super) fn editor_wheel(
        &mut self,
        scene: &mut Scene,
        input: Input,
        target: Option<NodeId>,
        scale: f64,
    ) -> Input {
        let Input::Scroll {
            delta_x_px,
            delta_y_px,
        } = input
        else {
            return input;
        };
        let Some(node) = target else {
            return input;
        };
        let Some(field) = self.widgets.text_field(node) else {
            return input;
        };
        let Some(bounds) = scene.widget_bounds(node) else {
            return input;
        };
        let theme = self.widgets.text_theme(node);
        let Some(wheel) = self
            .text
            .get_or_insert_with(TextPainter::new)
            .editor_scroll(field, bounds, (delta_x_px, delta_y_px), theme, scale)
        else {
            return input;
        };
        if wheel.remaining != (delta_x_px, delta_y_px) {
            self.widgets
                .text_field_mut(node)
                .unwrap()
                .scroll_to(wheel.offset);
            scene.invalidate_content(node);
        }
        Input::Scroll {
            delta_x_px: wheel.remaining.0,
            delta_y_px: wheel.remaining.1,
        }
    }

    pub(super) fn editor_pointer(
        &mut self,
        scene: &mut Scene,
        input: Input,
        route: Routing,
        pointer: Option<PointPx>,
        scale: f64,
        extend: bool,
    ) {
        if self.ime.drag.is_some_and(|(owner, version)| {
            scene.capture_owner() != Some(owner) || scene.capture_version() != version
        }) || matches!(
            input,
            Input::WindowFocused { focused: false }
                | Input::PointerButton {
                    button: PointerButton::Primary,
                    phase: Phase::Released
                }
        ) {
            self.ime.drag = None;
        }
        let Some(node) = route.target else { return };
        let Some(field) = self.widgets.text_field(node) else {
            return;
        };
        let Some(bounds) = scene.widget_bounds(node) else {
            return;
        };
        let theme = self.widgets.text_theme(node);
        match input {
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Pressed,
            }
            | Input::PointerMoved { .. }
                if !field.composing() && scene.focus() == Some(node) =>
            {
                let press = matches!(input, Input::PointerButton { .. });
                if (press || self.ime.drag == Some((node, scene.capture_version())))
                    && let Some(point) = pointer
                    && let Some(caret) = self
                        .text
                        .get_or_insert_with(TextPainter::new)
                        .editor_hit(field, bounds, point, theme, scale)
                {
                    self.widgets
                        .text_field_mut(node)
                        .unwrap()
                        .select(caret, extend || !press);
                    if press && scene.capture_owner() == Some(node) {
                        self.ime.drag = Some((node, scene.capture_version()));
                    }
                    scene.invalidate_content(node);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
