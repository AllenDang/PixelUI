//! The native AppKit shell borrows the retained TextField's actual transaction.
use super::*;
use crate::text::{
    Direction, TextError, TextMode, Utf16Range,
    appkit::{Borrowed, Snapshot},
};
use crate::widgets::TextMotion;

impl NativeWidgetFrame {
    /// An editor's native context expires on focus loss, even if a callback batch returns to it.
    pub fn appkit_text_epoch(&self) -> Option<u64> {
        self.text_node().map(|_| self.model.scene.focus_version())
    }

    /// Native responder editing, separate from the retained widget key router.
    /// False lets the shell deliver the key to focus traversal, suggestions or commands.
    pub fn appkit_editor_key(&mut self, key: Key, extend: bool, repeat: bool) -> bool {
        let Some(node) = self.focused_text() else {
            return false;
        };
        let state = &mut self.widgets;
        if !extend
            && state
                .widgets
                .text_field(node)
                .is_some_and(|field| !field.composing())
            && state.composite_editor_key(&mut self.model.scene, node, key, repeat)
        {
            return true;
        }
        let field = state
            .widgets
            .text_field_mut(node)
            .expect("focused text field");
        if field.composing() {
            return !matches!(key, Key::Tab(_) | Key::Escape);
        }
        let edit = match key {
            Key::Backspace => Edit::Delete(Direction::Backward),
            Key::Delete => Edit::Delete(Direction::Forward),
            Key::Left | Key::Right => Edit::Move {
                direction: if key == Key::Left {
                    Direction::Backward
                } else {
                    Direction::Forward
                },
                extend,
            },
            Key::Down if !extend && field.suggestions.is_some() => return false,
            Key::Up | Key::Down => {
                let motion = if key == Key::Up {
                    TextMotion::Up
                } else {
                    TextMotion::Down
                };
                state.move_text_caret(&mut self.model.scene, node, self.scale, motion, extend);
                return true;
            }
            Key::Enter if field.is_search() => {
                return state.search_key(&mut self.model.scene, node, key, repeat);
            }
            Key::Enter if field.editor().mode() == TextMode::MultiLine => Edit::Insert("\n"),
            Key::Enter if field.submit.is_some() && !extend => return repeat,
            Key::Enter => return true,
            Key::Escape => return state.search_key(&mut self.model.scene, node, key, repeat),
            Key::Command(command) => {
                return state.editor_command(&mut self.model.scene, node, command, true);
            }
            _ => return false,
        };
        let before = field.editor().last_document_edit();
        if field.apply(edit).is_ok() {
            state.edited(&mut self.model.scene, node, before);
        }
        true
    }

    /// Cancel even an active native transaction whose current mark is empty.
    pub fn appkit_cancel(&mut self) -> bool {
        let Some(node) = self.text_node() else {
            return false;
        };
        self.widgets.cancel_text(&mut self.model.scene, node)
    }

    pub fn appkit_snapshot(&self) -> Option<Snapshot> {
        Some(Snapshot::from_editor(self.editor()?))
    }

    pub fn appkit_substring(&self, proposed: Utf16Range) -> Option<(String, Utf16Range)> {
        Snapshot::substring(self.editor()?, proposed).ok()
    }

    pub fn appkit_mark(
        &mut self,
        value: &str,
        selected: Option<Utf16Range>,
        replacement: Option<Utf16Range>,
    ) -> Result<bool, TextError> {
        self.appkit_transaction(|client| client.set_marked(value, selected, replacement))
    }

    pub fn appkit_insert(
        &mut self,
        value: &str,
        replacement: Option<Utf16Range>,
    ) -> Result<bool, TextError> {
        self.appkit_transaction(|client| client.insert(value, replacement))
    }

    pub fn appkit_unmark(&mut self) -> Result<bool, TextError> {
        self.appkit_transaction(|client| client.unmark())
    }

    /// Physical geometry for the first visual fragment of an AppKit query.
    /// An unspecified range or unavailable context can only use the caret anchor.
    pub fn appkit_first_rect(
        &mut self,
        requested: Option<Utf16Range>,
    ) -> Option<(RectPx, f64, Option<Utf16Range>)> {
        let node = self.text_node()?;
        let scene = &self.model.scene;
        let state = &mut self.widgets;
        let field = state.widgets.text_field(node)?;
        let Some(range) = requested.filter(|_| field.editor().permits_surrounding()) else {
            return self
                .candidate_anchor()
                .map(|(rect, scale)| (rect, scale, None));
        };
        let bounds = scene.widget_bounds(node)?;
        let clip = scene.widget_clip(node)?;
        let theme = state.widgets.text_theme(node);
        let (rect, actual) = state
            .text
            .get_or_insert_with(TextPainter::new)
            .editor_first_fragment(field, (bounds, clip), theme, self.scale, range)?;
        Some((rect, self.scale, Some(actual)))
    }
    pub fn appkit_index_at(&mut self, point: PointPx) -> Option<usize> {
        let node = self.text_node()?;
        let scene = &self.model.scene;
        if !scene.widget_clip(node)?.contains(point) {
            return None;
        }
        let bounds = scene.widget_bounds(node)?;
        let state = &mut self.widgets;
        let field = state.widgets.text_field(node)?;
        let theme = state.widgets.text_theme(node);
        let byte = state
            .text
            .get_or_insert_with(TextPainter::new)
            .editor_hit(field, bounds, point, theme, self.scale)?;
        let text = Snapshot::from_editor(field.editor()).text;
        Some(text.get(..byte)?.encode_utf16().count())
    }

    fn appkit_transaction<T>(
        &mut self,
        action: impl FnOnce(&mut Borrowed<'_>) -> Result<T, TextError>,
    ) -> Result<bool, TextError> {
        let Some(node) = self.text_node() else {
            return Ok(false);
        };
        let state = &mut self.widgets;
        let field = state
            .widgets
            .text_field_mut(node)
            .expect("focused text field");
        let before = field.editor().last_document_edit();
        field.appkit_transaction(action)?;
        state.edited(&mut self.model.scene, node, before);
        Ok(true)
    }
}
