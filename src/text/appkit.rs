//! Pure UTF-16 translation for an AppKit text client. No Cocoa types or OS state.

use super::*;

/// Owns a text editor and translates AppKit-style UTF-16 requests. The host
/// still owns Cocoa callbacks and focus; this type has no native side effects.
pub struct Client {
    editor: TextEditor,
    session: Option<ImeSession>,
    replacement: Option<ByteRange>,
}

pub(crate) struct Borrowed<'a> {
    pub(crate) editor: &'a mut TextEditor,
    pub(crate) session: &'a mut Option<ImeSession>,
    pub(crate) replacement: &'a mut Option<ByteRange>,
}

/// AppKit queries the projected document, including the provisional marked text.
pub struct Snapshot {
    pub text: String,
    pub selected: Utf16Range,
    pub marked: Option<Utf16Range>,
    pub caret_byte: Option<usize>,
}

impl Client {
    /// Takes ownership of the editor, including any existing IME transaction.
    pub fn new(editor: TextEditor) -> Self {
        let (session, replacement) = editor.composition.as_ref().map_or((None, None), |mark| {
            (Some(mark.session), Some(mark.replacement))
        });
        Self {
            editor,
            session,
            replacement,
        }
    }

    pub fn committed(&self) -> &str {
        self.editor.text()
    }
    pub fn edit(&mut self, edit: Edit<'_>) -> Result<bool, TextError> {
        self.editor.apply(edit)
    }

    /// Raw owner-side view, including preedit. `allow_context` only gates
    /// `substring`, not snapshots or reads of the committed value.
    pub fn snapshot(&self) -> Snapshot {
        Snapshot::from_editor(&self.editor)
    }

    /// Query UTF-16 context in the projected document. A range extending past
    /// the end is clipped; a split surrogate or disabled context is an error.
    pub fn substring(&self, range: Utf16Range) -> Result<(String, Utf16Range), TextError> {
        Snapshot::substring(&self.editor, range)
    }

    /// Update preedit. `selected` is UTF-16 relative to `text`; `replace` is
    /// relative to a nonempty existing mark, or to committed text otherwise.
    pub fn set_marked(
        &mut self,
        text: &str,
        selected: Option<Utf16Range>,
        replace: Option<Utf16Range>,
    ) -> Result<(), TextError> {
        self.borrowed().set_marked(text, selected, replace)
    }

    /// Commit text, optionally replacing a UTF-16 range in the projected
    /// document. Unaffected marked fragments are included in the same undo unit.
    pub fn insert(&mut self, text: &str, replace: Option<Utf16Range>) -> Result<bool, TextError> {
        self.borrowed().insert(text, replace)
    }

    /// Commit the current marked text. An empty mark is canceled without editing.
    pub fn unmark(&mut self) -> Result<bool, TextError> {
        self.borrowed().unmark()
    }

    /// Discard the active mark without committing it.
    pub fn cancel(&mut self) {
        self.borrowed().cancel();
    }

    fn borrowed(&mut self) -> Borrowed<'_> {
        Borrowed {
            editor: &mut self.editor,
            session: &mut self.session,
            replacement: &mut self.replacement,
        }
    }
}

impl Snapshot {
    pub(crate) fn from_editor(editor: &TextEditor) -> Self {
        let display = editor.display();
        let mut text = String::with_capacity(
            display.before.len() + display.marked.len() + display.after.len(),
        );
        text.push_str(display.before);
        text.push_str(display.marked);
        text.push_str(display.after);
        let marked = (!display.marked.is_empty()).then(|| {
            bytes_to_utf16(
                &text,
                ByteRange {
                    start: display.before.len(),
                    end: display.before.len() + display.marked.len(),
                },
            )
            .unwrap()
        });
        let selected = bytes_to_utf16(&text, display.selection).unwrap();
        Snapshot {
            text,
            selected,
            marked,
            caret_byte: display.caret,
        }
    }

    /// Returns only allowed context; proposed ranges crossing the document end are clipped.
    pub(crate) fn substring(
        editor: &TextEditor,
        range: Utf16Range,
    ) -> Result<(String, Utf16Range), TextError> {
        if !editor.options.allow_context {
            return Err(TextError::ContextUnavailable);
        }
        let doc = Self::from_editor(editor).text;
        let length = doc.encode_utf16().count();
        if range.location > length {
            return Err(TextError::InvalidUtf16Range { range });
        }
        let actual = Utf16Range {
            length: range.length.min(length - range.location),
            ..range
        };
        let bytes = utf16_to_bytes(&doc, actual)?;
        Ok((doc[bytes.start..bytes.end].into(), actual))
    }
}

impl Borrowed<'_> {
    /// With an existing mark an explicit range is relative to that mark. With no mark,
    /// an explicit range names committed storage. Selection is relative to the inserted text.
    pub fn set_marked(
        &mut self,
        text: &str,
        selected: Option<Utf16Range>,
        replace: Option<Utf16Range>,
    ) -> Result<(), TextError> {
        let display = self.editor.display();
        let previous = display.marked;
        let mut updated;
        let replacement = match (replace, previous.is_empty()) {
            (Some(range), true) => utf16_to_bytes(self.editor.text(), range)?,
            (Some(range), false) => {
                let bytes = utf16_to_bytes(previous, range)?;
                let preserved = previous.len() - (bytes.end - bytes.start);
                if text.len()
                    > self
                        .editor
                        .options
                        .max_preedit_bytes
                        .saturating_sub(preserved)
                {
                    return Err(TextError::LimitExceeded {
                        maximum: self.editor.options.max_preedit_bytes,
                    });
                }
                updated = previous.to_owned();
                updated.replace_range(bytes.start..bytes.end, text);
                let selection = selected
                    .map(|selection| utf16_to_bytes(text, selection))
                    .transpose()?
                    .map(|selection| ByteRange {
                        start: bytes.start + selection.start,
                        end: bytes.start + selection.end,
                    });
                return self.store_mark(&updated, selection, self.replacement.unwrap());
            }
            (None, _) => self
                .replacement
                .unwrap_or_else(|| self.editor.selection().range()),
        };
        let selected = selected
            .map(|range| utf16_to_bytes(text, range))
            .transpose()?;
        self.store_mark(text, selected, replacement)
    }

    fn store_mark(
        &mut self,
        text: &str,
        selection: Option<ByteRange>,
        replacement: ByteRange,
    ) -> Result<(), TextError> {
        let had_session = self.session.is_some();
        let session = self.session()?;
        let result = self
            .editor
            .preedit(session, text, selection, Some(self.version(replacement)));
        if result.is_ok() {
            *self.replacement = Some(replacement);
        } else if !had_session {
            self.cancel();
        }
        result
    }

    /// Explicit insertion uses UTF-16 offsets in the projected document, not the mark.
    /// Partial replacements preserve unaffected marked fragments in the single undo unit.
    /// Disjoint edits during an active mark are rejected rather than silently losing the mark.
    pub fn insert(&mut self, text: &str, replace: Option<Utf16Range>) -> Result<bool, TextError> {
        let mut combined;
        let mut value = text;
        let range = if let Some(replace) = replace {
            let snapshot = Snapshot::from_editor(self.editor);
            let range = utf16_to_bytes(&snapshot.text, replace)?;
            if let Some(original) = self.replacement.filter(|_| snapshot.marked.is_some()) {
                let mark = utf16_to_bytes(&snapshot.text, snapshot.marked.unwrap())?;
                if range.end < mark.start || range.start > mark.end {
                    return Err(TextError::CompositionActive);
                } else {
                    let preserved_before = range.start.saturating_sub(mark.start);
                    let preserved_after = mark.end.saturating_sub(range.end);
                    if text.len()
                        > self
                            .editor
                            .options
                            .max_document_bytes
                            .saturating_sub(preserved_before + preserved_after)
                    {
                        return Err(TextError::LimitExceeded {
                            maximum: self.editor.options.max_document_bytes,
                        });
                    }
                    combined =
                        String::with_capacity(preserved_before + text.len() + preserved_after);
                    combined.push_str(&snapshot.text[mark.start..mark.start + preserved_before]);
                    combined.push_str(text);
                    combined.push_str(&snapshot.text[mark.end - preserved_after..mark.end]);
                    value = &combined;
                    Some(ByteRange {
                        start: range.start.min(original.start),
                        end: original.end + range.end.saturating_sub(mark.end),
                    })
                }
            } else {
                Some(range)
            }
        } else {
            None
        };
        let had_session = self.session.is_some();
        let session = self.session()?;
        let result = self
            .editor
            .commit_ime(session, value, range.map(|range| self.version(range)));
        if result.is_ok() {
            *self.session = None;
            *self.replacement = None;
        } else if !had_session {
            self.cancel();
        }
        result
    }

    pub fn unmark(&mut self) -> Result<bool, TextError> {
        let marked = self.editor.display().marked;
        if marked.is_empty() {
            self.cancel();
            Ok(false)
        } else {
            let marked = marked.to_owned();
            self.insert(&marked, None)
        }
    }

    /// Called on focus loss or explicit cancellation, before native discard is requested.
    pub fn cancel(&mut self) {
        if let Some(session) = self.session.take() {
            let _ = self.editor.cancel_ime(session);
        }
        *self.replacement = None;
    }

    fn session(&mut self) -> Result<ImeSession, TextError> {
        if let Some(session) = *self.session {
            return Ok(session);
        }
        let session = self.editor.begin_ime()?;
        *self.session = Some(session);
        Ok(session)
    }

    fn version(&self, range: ByteRange) -> VersionedRange {
        VersionedRange {
            range,
            revision: self.editor.revision(),
        }
    }
}

#[cfg(test)]
mod tests;
