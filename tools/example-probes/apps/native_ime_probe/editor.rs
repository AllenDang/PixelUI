use pixelui::text::{ByteRange, Direction, Edit, ImeSession, TextEditor, TextOptions};
use winit::event::Ime;

const MAX_FIELD_BYTES: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    First,
    Second,
}

impl Field {
    pub const ALL: [Self; 2] = [Self::First, Self::Second];

    pub fn index(self) -> usize {
        match self {
            Self::First => 0,
            Self::Second => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Route {
    #[default]
    Inactive,
    Active(Field),
    AwaitingDisabled(Option<Field>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImeRequest {
    Enable,
    Disable,
}

pub struct Editor {
    values: [TextEditor; 2],
    route: Route,
    native_enabled: bool,
    composing: bool,
    session: Option<(Field, ImeSession)>,
}

impl Default for Editor {
    fn default() -> Self {
        let options = TextOptions {
            max_document_bytes: MAX_FIELD_BYTES,
            max_preedit_bytes: MAX_FIELD_BYTES,
            ..TextOptions::default()
        };
        Self {
            values: std::array::from_fn(|_| TextEditor::new(options, String::new()).unwrap()),
            route: Route::Inactive,
            native_enabled: false,
            composing: false,
            session: None,
        }
    }
}

impl Editor {
    pub fn active(&self) -> Option<Field> {
        if let Route::Active(field) = self.route {
            Some(field)
        } else {
            None
        }
    }

    pub fn keyboard_blocked(&self) -> bool {
        self.composing || matches!(self.route, Route::AwaitingDisabled(_))
    }

    pub fn focus(&mut self, target: Option<Field>) -> Option<ImeRequest> {
        if matches!(self.route, Route::AwaitingDisabled(_)) {
            self.route = Route::AwaitingDisabled(target);
            return None;
        }
        if self.active() == target {
            return None;
        }
        if self.native_enabled || self.composing {
            // Do not make the next field a recipient while the old native context resets.
            self.route = Route::AwaitingDisabled(target);
            self.clear_marked();
            Some(ImeRequest::Disable)
        } else {
            self.clear_marked();
            Some(self.activate(target))
        }
    }

    pub fn ime(&mut self, event: Ime) -> Option<ImeRequest> {
        if event == Ime::Disabled {
            self.native_enabled = false;
            self.clear_marked();
            if let Route::AwaitingDisabled(target) = self.route {
                let request = self.activate(target);
                return (request == ImeRequest::Enable).then_some(request);
            }
            return None;
        }
        let field = self.active()?;
        match event {
            Ime::Enabled => self.native_enabled = true,
            Ime::Preedit(marked, cursor) => {
                let session = self.session_for(field)?;
                self.composing = !marked.is_empty();
                let cursor = cursor
                    .filter(|&(start, end)| {
                        start <= end
                            && marked.is_char_boundary(start)
                            && marked.is_char_boundary(end)
                    })
                    .map(|(start, end)| ByteRange { start, end });
                let editor = &mut self.values[field.index()];
                if editor.preedit(session, &marked, cursor, None).is_err() {
                    let _ = editor.preedit(session, "", None, None);
                }
            }
            Ime::Commit(text) => {
                let session = self.session_for(field)?;
                let _ = self.values[field.index()].commit_ime(session, &text, None);
                self.clear_marked();
            }
            Ime::Disabled => unreachable!("handled before dispatch"),
        }
        None
    }

    pub fn type_text(&mut self, text: &str) -> bool {
        if self.keyboard_blocked() {
            return false;
        }
        self.edit(Edit::Insert(text))
    }

    pub fn backspace(&mut self) -> bool {
        if self.keyboard_blocked() {
            return false;
        }
        self.edit(Edit::Delete(Direction::Backward))
    }

    pub fn value(&self, field: Field) -> &str {
        self.values[field.index()].text()
    }

    pub fn composition(&self, field: Field) -> (&str, Option<(usize, usize)>) {
        if self.active() == Some(field) {
            let display = self.values[field.index()].display();
            let selection = if display.marked.is_empty() || display.caret.is_none() {
                None
            } else {
                let base = display.before.len();
                Some((display.selection.start - base, display.selection.end - base))
            };
            (display.marked, selection)
        } else {
            ("", None)
        }
    }

    fn activate(&mut self, target: Option<Field>) -> ImeRequest {
        if let Some(field) = target {
            self.route = Route::Active(field);
            ImeRequest::Enable
        } else {
            self.route = Route::Inactive;
            ImeRequest::Disable
        }
    }

    fn clear_marked(&mut self) {
        self.composing = false;
        if let Some((field, session)) = self.session.take() {
            let _ = self.values[field.index()].cancel_ime(session);
        }
    }

    fn edit(&mut self, edit: Edit<'_>) -> bool {
        let Some(field) = self.active() else {
            return false;
        };
        self.clear_marked();
        self.values[field.index()].apply(edit).unwrap_or(false)
    }

    fn session_for(&mut self, field: Field) -> Option<ImeSession> {
        if let Some((active, session)) = self.session {
            debug_assert_eq!(active, field);
            return Some(session);
        }
        let session = self.values[field.index()].begin_ime().ok()?;
        self.session = Some((field, session));
        Some(session)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Field::{First, Second};

    #[test]
    fn rejected_marked_text_still_suppresses_application_keys() {
        let mut editor = Editor::default();
        editor.focus(Some(First));
        editor.ime(Ime::Preedit("\n".into(), None));
        assert_eq!(editor.composition(First), ("", None));
        assert!(editor.keyboard_blocked());
        assert!(!editor.type_text("x"));
        editor.ime(Ime::Preedit(String::new(), None));
        assert!(editor.type_text("字"));
    }

    #[test]
    fn preedit_is_transient_and_commit_edits_once() {
        let mut editor = Editor::default();
        assert_eq!(editor.focus(Some(First)), Some(ImeRequest::Enable));
        editor.ime(Ime::Enabled);
        editor.ime(Ime::Preedit("にほん".into(), Some((3, 9))));
        assert_eq!(editor.composition(First), ("にほん", Some((3, 9))));
        assert_eq!(editor.value(First), "");
        assert!(!editor.type_text("n"));
        assert!(!editor.backspace());
        editor.ime(Ime::Preedit(String::new(), None));
        assert_eq!(editor.value(First), "");
        editor.ime(Ime::Commit("日本".into()));
        assert_eq!(editor.value(First), "日本");
        assert_eq!(editor.composition(First), ("", None));
        editor.ime(Ime::Commit("語".into()));
        assert_eq!(editor.value(First), "日本語");
    }

    #[test]
    fn focus_change_waits_for_native_disable_and_discards_events_in_flight() {
        let mut editor = Editor::default();
        editor.focus(Some(First));
        editor.type_text("A");
        editor.ime(Ime::Enabled);
        editor.ime(Ime::Preedit("ㅎ".into(), Some((0, 3))));
        assert_eq!(editor.focus(Some(Second)), Some(ImeRequest::Disable));
        assert_eq!(editor.active(), None);
        editor.ime(Ime::Preedit("한".into(), Some((3, 3))));
        editor.ime(Ime::Commit("한".into()));
        assert!(!editor.type_text("lost"));
        assert_eq!(editor.ime(Ime::Disabled), Some(ImeRequest::Enable));
        editor.ime(Ime::Commit("中文".into()));
        assert_eq!(editor.value(First), "A");
        assert_eq!(editor.value(Second), "中文");
    }

    #[test]
    fn window_focus_loss_can_cancel_the_pending_target() {
        let mut editor = Editor::default();
        editor.focus(Some(First));
        editor.ime(Ime::Enabled);
        editor.focus(Some(Second));
        editor.focus(None);
        assert_eq!(editor.ime(Ime::Disabled), None);
        editor.ime(Ime::Commit("lost".into()));
        assert_eq!(editor.value(Second), "");
        assert_eq!(editor.active(), None);
    }

    #[test]
    fn validates_byte_offsets_and_deletes_a_whole_grapheme() {
        let mut editor = Editor::default();
        editor.focus(Some(First));
        editor.ime(Ime::Preedit("字".into(), Some((1, 3))));
        assert_eq!(editor.composition(First), ("字", None));
        editor.ime(Ime::Preedit(String::new(), None));
        assert!(editor.type_text("中👩\u{200d}💻"));
        assert!(!editor.type_text("\n"));
        assert!(editor.backspace());
        assert_eq!(editor.value(First), "中");
    }
}
