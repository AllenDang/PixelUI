//! Feature-gated handoff of the production widget panel to the native shell experiment.
//! No OS handles, alternate painter, widget models, or public backend selection.

#[cfg(all(target_os = "macos", feature = "macos-native-shell-experiment"))]
mod appkit_client;

#[cfg(feature = "desktop-services")]
mod desktop_host;
#[cfg(all(feature = "desktop-services", target_os = "linux"))]
pub use desktop_host::NativeX11SystemClipboard;
#[cfg(feature = "desktop-services")]
pub use desktop_host::{NativeDesktopHost, NativeInitialFrames};

use super::*;
use super::{
    presentation::{arrange_frame, paint_canvas},
    window_input::dispatch_input,
};
use crate::{
    damage::FramePlan,
    scene::NodeId,
    text::{Edit, TextEditor},
};

pub struct NativeWidgetFrame {
    model: SceneWindow,
    widgets: WidgetPanel,
    input: InputState,
    extent: Option<ExtentPx>,
    arrangement: Option<(ExtentPx, Scale)>,
    damage: DamageJournal,
    words: Vec<u32>,
    pending_damage: Option<RectPx>,
    scale: f64,
    layout_failed: bool,
    host_focused: bool,
    last_tick_visible: bool,
    #[cfg(feature = "desktop-services")]
    handler: Option<Box<DesktopCallback>>,
    #[cfg(feature = "desktop-services")]
    initial_callback: bool,
}

struct PreparedFrame<'a> {
    extent: ExtentPx,
    area: RectPx,
    words: &'a [u32],
    plan: FramePlan<'a>,
    pending_damage: &'a mut Option<RectPx>,
}

impl NativeWidgetFrame {
    pub fn new(window: WidgetWindow) -> Result<Self, SceneAppError> {
        let (model, widgets) = widget_parts(window).map_err(SceneAppError::Widget)?;
        Ok(Self::from_parts(model, widgets))
    }

    fn from_parts(model: SceneWindow, widgets: WidgetPanel) -> Self {
        Self {
            model,
            widgets,
            input: InputState::default(),
            extent: None,
            arrangement: None,
            damage: DamageJournal::default(),
            words: Vec::new(),
            pending_damage: None,
            scale: 1.,
            layout_failed: false,
            host_focused: false,
            last_tick_visible: false,
            #[cfg(feature = "desktop-services")]
            handler: None,
            #[cfg(feature = "desktop-services")]
            initial_callback: false,
        }
    }

    pub fn options(&self) -> &WindowOptions {
        &self.model.options
    }

    #[cfg(all(target_os = "macos", feature = "macos-native-shell-experiment"))]
    pub fn needs_redraw(&self) -> bool {
        !self.layout_failed
            && (self.pending_damage.is_some()
                || self.model.scene.frame_pending()
                || self.widgets.widgets.layout_bindings_changed())
    }

    /// After a failed arrangement, input and presentation are suspended until
    /// a subsequent resize succeeds. Invalid arguments do not disturb a live frame.
    pub fn resize(&mut self, extent: ExtentPx, scale: f64) -> Result<(), SceneAppError> {
        Scale::new(scale).map_err(SceneAppError::Layout)?;
        let viewport = extent.bounds().map_err(SceneAppError::Raster)?;
        self.arrange_view(extent, viewport, scale)?;
        if self.extent != Some(extent) || self.scale != scale {
            self.extent = Some(extent);
            self.pending_damage = Some(viewport);
            self.damage.invalidate();
            self.scale = scale;
        }
        Ok(())
    }

    fn arrange_view(
        &mut self,
        extent: ExtentPx,
        viewport: RectPx,
        scale: f64,
    ) -> Result<(), SceneAppError> {
        let previous = self.text_node();
        let result = arrange_frame(
            &mut self.model,
            &mut self.arrangement,
            Some(&mut self.widgets),
            extent,
            viewport,
            scale,
        );
        if result.is_err() {
            self.layout_failed = true;
            self.extent = None;
            self.arrangement = None;
            self.pending_damage = None;
            self.damage.invalidate();
            self.widgets.pending = None;
            // Enter a local blur without losing the last OS focus notification.
            // InputState clears pointer/held state and remembers eligible focus.
            self.input.apply(
                &mut self.model.scene,
                Input::WindowFocused { focused: false },
            );
            let _ = self.model.scene.set_focus(None);
            let _ = self.model.scene.set_capture(None);
        } else if std::mem::take(&mut self.layout_failed) && self.host_focused {
            self.input.apply_filtered(
                &mut self.model.scene,
                Input::WindowFocused { focused: true },
                |scene, node| self.widgets.widgets.accepts_input_owner(scene, node),
            );
        }
        self.cancel_previous_mark(previous);
        result
    }

    pub fn input(&mut self, input: Input, extend_selection: bool) -> Result<(), SceneAppError> {
        if let Input::WindowFocused { focused } = input {
            self.host_focused = focused;
        }
        if self.layout_failed {
            return Ok(());
        }
        let previous = self.text_node();
        dispatch_input(
            &mut self.model.scene,
            &mut self.input,
            Some(&mut self.widgets),
            input,
            self.scale,
            extend_selection,
        )?;
        self.cancel_previous_mark(previous);
        Ok(())
    }

    fn cancel_previous_mark(&mut self, previous: Option<NodeId>) {
        self.widgets
            .widgets
            .reconcile_input_owners(&mut self.model.scene);
        if let Some(old) = previous.filter(|&node| self.text_node() != Some(node)) {
            self.widgets.cancel_text(&mut self.model.scene, old);
        }
        #[cfg(feature = "desktop-services")]
        if let Some((node, _)) = self.widgets.ime.clipboard
            && self.focused_text() != Some(node)
        {
            self.widgets.ime.clipboard = None;
        }
    }

    /// Used by a native driver to drain one event before applying the next input.
    #[cfg(all(target_os = "linux", feature = "desktop-services"))]
    pub fn has_pending_desktop_event(&self) -> bool {
        self.widgets.has_desktop_event()
    }

    /// Full platform-neutral snapshot for this native top-level; transports
    /// own platform object IDs, screen coordinates and diff/event delivery.
    #[cfg(feature = "accessibility")]
    pub fn accessibility_tree(&mut self) -> Option<accesskit::TreeUpdate> {
        let viewport = self.extent?.bounds().ok()?;
        let mut tree = self.widgets.widgets.ax_project(
            &mut self.model.scene,
            &self.model.options.title,
            viewport,
            self.scale,
        );
        if !self.input.focused() {
            tree.focus = accesskit::NodeId(0);
        }
        Some(tree)
    }

    #[cfg(all(target_os = "linux", feature = "accessibility"))]
    pub fn accessibility_changed(&self) -> bool {
        !self.layout_failed && (self.pending_damage.is_some() || self.model.scene.frame_pending())
    }

    #[cfg(all(target_os = "linux", feature = "accessibility"))]
    pub fn accessibility_focused(&self) -> bool {
        self.input.focused()
    }

    /// Route an OS accessibility request through the same retained action
    /// dispatcher as the ordinary runner. Drain the callback after each action.
    #[cfg(feature = "accessibility")]
    pub fn accessibility_action(&mut self, request: accesskit::ActionRequest) {
        if self.layout_failed {
            return;
        }
        let previous = self.text_node();
        if let Some(event) =
            self.widgets
                .widgets
                .ax_action(&mut self.model.scene, request, self.scale)
        {
            self.widgets.pending = Some(event);
        }
        self.cancel_previous_mark(previous);
    }

    // Only ordinary text fields can own a platform IME session.
    pub fn text_node(&self) -> Option<NodeId> {
        let node = self.focused_text()?;
        (!self.widgets.widgets.text_field(node)?.is_password()).then_some(node)
    }

    #[cfg(target_os = "linux")]
    pub fn private_text_focus(&self) -> bool {
        self.focused_text()
            .and_then(|node| self.widgets.widgets.text_field(node))
            .is_some_and(|field| field.is_password())
    }

    fn focused_text(&self) -> Option<NodeId> {
        if !self.input.focused() {
            return None;
        }
        let scene = &self.model.scene;
        let node = scene.focus()?;
        scene.widget_clip(node)?;
        self.widgets.widgets.text_field(node)?;
        Some(node)
    }

    /// A compositor-delivered printable key, not an IME commit. Passwords
    /// can use this local path without enabling an IME or exporting text.
    pub fn type_character(&mut self, ch: char) -> bool {
        let Some(node) = self.focused_text() else {
            return false;
        };
        if ch.is_control()
            || self
                .widgets
                .widgets
                .text_field(node)
                .is_none_or(|field| field.composing())
        {
            return false;
        }
        self.widgets
            .commit_text(&mut self.model.scene, node, ch.encode_utf8(&mut [0; 4]));
        true
    }

    #[cfg(target_os = "linux")]
    pub fn local_text_command(&mut self, command: crate::input::Shortcut) -> bool {
        self.focused_text().is_some_and(|node| {
            self.widgets.editor_command(
                &mut self.model.scene,
                node,
                command,
                cfg!(feature = "desktop-services"),
            )
        })
    }

    /// Plain local editing keys are separate from an IME commit or widget shortcut.
    #[cfg(target_os = "linux")]
    pub fn local_text_navigation(&mut self, key: Key, extend: bool, repeat: bool) -> bool {
        use crate::text::Direction;
        let Some(node) = self.focused_text() else {
            return false;
        };
        let state = &mut self.widgets;
        if matches!(key, Key::Enter | Key::Escape)
            && state.search_key(&mut self.model.scene, node, key, repeat)
        {
            return true;
        }
        let field = state
            .widgets
            .text_field_mut(node)
            .expect("focused text field");
        let edit = match key {
            Key::Left => Edit::Move {
                direction: Direction::Backward,
                extend,
            },
            Key::Right => Edit::Move {
                direction: Direction::Forward,
                extend,
            },
            Key::Backspace => Edit::Delete(Direction::Backward),
            Key::Delete => Edit::Delete(Direction::Forward),
            Key::Enter if field.editor().mode() == crate::text::TextMode::MultiLine => {
                Edit::Insert("\n")
            }
            Key::Enter if field.submit.is_some() && !extend => return repeat || field.composing(),
            _ => return false,
        };
        if !field.composing() {
            let before = field.editor().last_document_edit();
            if field.apply(edit).unwrap_or(false) {
                state.edited(&mut self.model.scene, node, before);
            }
        }
        true
    }

    #[cfg(target_os = "linux")]
    pub fn cancel_preedit(&mut self) -> bool {
        self.text_node()
            .is_some_and(|node| self.widgets.cancel_text(&mut self.model.scene, node))
    }

    /// Move within the visual line using the retained editor layout, not byte
    /// offsets from an IME. An active mark keeps ownership of the caret.
    pub fn local_text_line_edge(&mut self, end: bool, extend: bool) {
        use crate::widgets::TextMotion;
        if let Some(node) = self.focused_text() {
            self.widgets.move_text_caret(
                &mut self.model.scene,
                node,
                self.scale,
                if end {
                    TextMotion::End
                } else {
                    TextMotion::Home
                },
                extend,
            );
        }
    }

    /// Advance due presentation-only widget state without forcing idle frames.
    pub fn tick(
        &mut self,
        now: std::time::Instant,
        visible: bool,
    ) -> (Option<std::time::Instant>, bool) {
        self.last_tick_visible = visible;
        tick_widgets(
            &mut self.widgets.widgets,
            &mut self.model.scene,
            self.scale,
            now,
            visible && self.extent.is_some(),
            &self.input,
        )
    }

    /// Physical content bounds plus the device scale; the shell converts to protocol units.
    pub fn candidate_anchor(&mut self) -> Option<(RectPx, f64)> {
        let node = self.text_node()?;
        let rect = self
            .widgets
            .anchor_for(&self.model.scene, node, self.scale)?;
        Some((rect, self.scale))
    }

    pub fn editor(&self) -> Option<&TextEditor> {
        self.widgets.widgets.text_editor(self.text_node()?)
    }

    pub fn preedit(&mut self, value: &str, cursor: Option<(usize, usize)>) {
        if let Some(node) = self.text_node() {
            self.widgets
                .mark_text(&mut self.model.scene, node, value, cursor);
        }
    }

    pub fn commit(&mut self, value: &str) -> bool {
        let Some(node) = self.text_node() else {
            return false;
        };
        let state = &mut self.widgets;
        let before = state
            .widgets
            .text_editor(node)
            .expect("focused text field")
            .revision();
        state.commit_text(&mut self.model.scene, node, value);
        state
            .widgets
            .text_editor(node)
            .is_some_and(|editor| editor.revision() != before)
    }

    #[cfg(target_os = "linux")]
    pub fn ime_surrounding(&self, max_bytes: usize) -> Option<crate::text::SurroundingText<'_>> {
        self.editor()?.surrounding_snapshot(max_bytes).ok()
    }

    /// One native delete/commit transaction against the advertised revision.
    #[cfg(target_os = "linux")]
    pub fn commit_surrounding(
        &mut self,
        node: NodeId,
        value: &str,
        range: crate::text::VersionedRange,
    ) -> Result<bool, crate::text::TextError> {
        if self.text_node() != Some(node) {
            return Err(crate::text::TextError::StaleSession);
        }
        let state = &mut self.widgets;
        let field = state.widgets.text_field_mut(node).expect("focused field");
        let before = field.editor().last_document_edit();
        let result = field.commit_versioned(value, range);
        state.edited(&mut self.model.scene, node, before);
        result
    }

    pub fn edit(&mut self, edit: Edit<'_>) -> Result<bool, WidgetError> {
        let Some(node) = self.text_node() else {
            return Ok(false);
        };
        let state = &mut self.widgets;
        let field = state
            .widgets
            .text_field_mut(node)
            .expect("focused text field");
        if field.composing() {
            return Ok(false);
        }
        let before = field.editor().last_document_edit();
        let changed = field.apply(edit).map_err(WidgetError::Text)?;
        state.edited(&mut self.model.scene, node, before);
        Ok(changed)
    }

    pub fn submit(
        &mut self,
        expose: Option<RectPx>,
        send: impl FnOnce(ExtentPx, &[u32], RectPx) -> Result<(), Box<dyn Error>>,
    ) -> Result<(), SceneAppError> {
        let Some(frame) = self.prepare_submit(expose)? else {
            return Ok(());
        };
        send(frame.extent, frame.words, frame.area).map_err(SceneAppError::Surface)?;
        frame.plan.confirm();
        *frame.pending_damage = None;
        Ok(())
    }

    // Different native presenters share arrangement and painting, but each
    // remains responsible for confirming only its successful native submit.
    fn prepare_submit(
        &mut self,
        expose: Option<RectPx>,
    ) -> Result<Option<PreparedFrame<'_>>, SceneAppError> {
        let Some(extent) = self.extent else {
            return Ok(None);
        };
        if extent.width == 0 || extent.height == 0 {
            return Ok(None);
        }
        let viewport = extent.bounds().map_err(SceneAppError::Raster)?;
        self.arrange_view(extent, viewport, self.scale)?;
        // A resize can reach paint before the next timer sample. Reposition
        // the stack now, leaving pause and resume to the host's next tick.
        self.widgets.widgets.reflow_toasts(
            &mut self.model.scene,
            self.scale,
            self.last_tick_visible,
        );
        for change in [self.model.scene.take_damage(), expose]
            .into_iter()
            .flatten()
        {
            self.pending_damage = Some(self.pending_damage.map_or(change, |a| a.union(change)));
        }
        if self.pending_damage.is_none() {
            return Ok(None);
        }
        let stride = extent.width as usize;
        let length = stride
            .checked_mul(extent.height as usize)
            .ok_or(SceneAppError::FrameAllocation)?;
        self.words
            .try_reserve_exact(length.saturating_sub(self.words.len()))
            .map_err(|_| SceneAppError::FrameAllocation)?;
        self.words.resize(length, 0);
        let plan = self
            .damage
            .plan(extent, 1, self.pending_damage)
            .map_err(SceneAppError::Raster)?;
        if let Some(area) = plan.repaint() {
            // Only repaint words within the required damage. The rest of the
            // buffer is already flattened XRGB and must not be blended again.
            let mut canvas = Canvas::new_native_region(&mut self.words, extent, stride, area)
                .map_err(SceneAppError::Raster)?;
            paint_canvas(
                &mut self.model.scene,
                &mut canvas,
                area,
                Some((&mut self.widgets, self.scale)),
            )?;
            canvas.finish_native_words(self.model.background);
            return Ok(Some(PreparedFrame {
                extent,
                area,
                words: &self.words,
                plan,
                pending_damage: &mut self.pending_damage,
            }));
        }
        self.pending_damage = None;
        Ok(None)
    }
}

#[cfg(test)]
mod tests;
