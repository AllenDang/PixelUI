//! Bounded UTF-8 editor transactions and a revision-aware native text boundary.

use std::{
    collections::VecDeque,
    fmt,
    sync::atomic::{AtomicU64, Ordering},
};

use unicode_segmentation::UnicodeSegmentation;

#[cfg(feature = "appkit-client")]
pub mod appkit;
mod clipboard;
mod ranges;
#[cfg(all(
    feature = "desktop-services",
    any(target_os = "linux", all(test, feature = "text-widgets"))
))]
pub(crate) use clipboard::PendingClipboardWrite;
pub use clipboard::{ClipboardAction, ClipboardError, ClipboardWrite, TextClipboard};
pub use ranges::{ByteRange, Selection, Utf16Range, bytes_to_utf16, utf16_to_bytes};

static NEXT_DOCUMENT: AtomicU64 = AtomicU64::new(1);
static NEXT_SESSION: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextMode {
    SingleLine,
    MultiLine,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextOptions {
    pub mode: TextMode,
    pub max_document_bytes: usize,
    pub max_preedit_bytes: usize,
    pub undo_entries: usize,
    pub undo_bytes: usize,
    pub allow_context: bool,
}

impl Default for TextOptions {
    fn default() -> Self {
        Self {
            mode: TextMode::SingleLine,
            max_document_bytes: 65536,
            max_preedit_bytes: 4096,
            undo_entries: 64,
            undo_bytes: 262144,
            allow_context: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Revision {
    document: u64,
    generation: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImeSession(u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VersionedRange {
    pub revision: Revision,
    pub range: ByteRange,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Backward,
    Forward,
}

pub enum Edit<'a> {
    Insert(&'a str),
    Select(Selection),
    Move { direction: Direction, extend: bool },
    Delete(Direction),
    ReplaceAll(&'a str),
    Undo,
    Redo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextError {
    InvalidByteRange { range: ByteRange },
    InvalidUtf16Range { range: Utf16Range },
    NotGraphemeBoundary { index: usize },
    InvalidCharacter,
    LimitExceeded { maximum: usize },
    CompositionActive,
    StaleSession,
    StaleRevision,
    ContextUnavailable,
    CounterExhausted,
}

impl fmt::Display for TextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for TextError {}

/// Selection uses byte offsets relative to `text`. `base` maps that window into the document.
pub struct SurroundingText<'a> {
    pub text: &'a str,
    pub base: usize,
    pub selection: ByteRange,
    pub revision: Revision,
}

/// Paint-ready spans. Only the middle span is marked text; document/history remain unchanged.
/// `caret` and `selection` refer to the concatenation of the three spans, in UTF-8 bytes.
pub struct TextDisplay<'a> {
    pub before: &'a str,
    pub marked: &'a str,
    pub after: &'a str,
    pub caret: Option<usize>,
    pub selection: ByteRange,
}

struct Composition {
    session: ImeSession,
    replacement: ByteRange,
    mark: Option<(String, Option<ByteRange>)>,
}

struct Change {
    start: usize,
    removed: String,
    inserted: String,
    before: Selection,
    after: Selection,
}

impl Change {
    fn cost(&self) -> usize {
        self.removed.len().saturating_add(self.inserted.len())
    }
}

pub struct TextEditor {
    options: TextOptions,
    text: String,
    selection: Selection,
    revision: Revision,
    #[cfg(feature = "text-widgets")]
    last_document_edit: u64,
    composition: Option<Composition>,
    undo: VecDeque<Change>,
    redo: Vec<Change>,
    undo_bytes: usize,
}

impl TextEditor {
    #[cfg(feature = "text-widgets")]
    pub(crate) fn forget_history(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.undo_bytes = 0;
    }

    pub fn new(options: TextOptions, text: String) -> Result<Self, TextError> {
        validate(&text, options.mode, options.max_document_bytes)?;
        let selection = Selection::collapsed(text.len());
        let document = NEXT_DOCUMENT
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .map_err(|_| TextError::CounterExhausted)?;
        Ok(Self {
            options,
            text,
            selection,
            revision: Revision {
                document,
                generation: 0,
            },
            #[cfg(feature = "text-widgets")]
            last_document_edit: 0,
            composition: None,
            undo: VecDeque::new(),
            redo: Vec::new(),
            undo_bytes: 0,
        })
    }

    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn mode(&self) -> TextMode {
        self.options.mode
    }
    pub fn selection(&self) -> Selection {
        self.selection
    }
    /// True while a text input transaction is active, even if it has not
    /// drawn a mark yet. Defer commands that consume or clear the draft.
    pub fn is_composing(&self) -> bool {
        self.composition.is_some()
    }

    /// Identifies the current committed text and selection in this document.
    pub fn revision(&self) -> Revision {
        self.revision
    }

    // Document generation for observers; changing selection still advances the
    // native context revision but is not a text change.
    #[cfg(feature = "text-widgets")]
    pub(crate) fn last_document_edit(&self) -> u64 {
        self.last_document_edit
    }

    pub fn apply(&mut self, edit: Edit<'_>) -> Result<bool, TextError> {
        self.require_idle()?;
        match edit {
            Edit::Insert(text) => self.replace(self.selection.range(), text),
            Edit::ReplaceAll(text) => self.replace(
                ByteRange {
                    start: 0,
                    end: self.text.len(),
                },
                text,
            ),
            Edit::Select(selection) => self.select(selection),
            Edit::Move { direction, extend } => {
                let selected = self.selection.range();
                let caret = if !extend && selected.start != selected.end {
                    match direction {
                        Direction::Backward => selected.start,
                        Direction::Forward => selected.end,
                    }
                } else {
                    self.neighbor(direction)
                };
                self.select(Selection {
                    anchor: if extend { self.selection.anchor } else { caret },
                    caret,
                })
            }
            Edit::Delete(direction) => {
                let mut selected = self.selection.range();
                if selected.start == selected.end {
                    let adjacent = self.neighbor(direction);
                    selected.start = selected.start.min(adjacent);
                    selected.end = selected.end.max(adjacent);
                }
                self.replace(selected, "")
            }
            Edit::Undo => self.replay(false),
            Edit::Redo => self.replay(true),
        }
    }

    /// Starts a native composition scope. Foreign and superseded tokens are rejected.
    pub fn begin_ime(&mut self) -> Result<ImeSession, TextError> {
        self.require_idle()?;
        let session = ImeSession(
            NEXT_SESSION
                .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
                .map_err(|_| TextError::CounterExhausted)?,
        );
        self.composition = Some(Composition {
            session,
            replacement: self.selection.range(),
            mark: None,
        });
        Ok(session)
    }

    /// `selection` uses UTF-8 offsets within `marked`, not the document. `None` hides the caret.
    pub fn preedit(
        &mut self,
        session: ImeSession,
        marked: &str,
        selection: Option<ByteRange>,
        replacement: Option<VersionedRange>,
    ) -> Result<(), TextError> {
        let replacement = self.native_range(session, replacement)?;
        validate(marked, self.options.mode, self.options.max_preedit_bytes)?;
        if let Some(range) = selection {
            range.checked(marked)?;
        }
        let composition = self.composition.as_mut().unwrap();
        composition.replacement = replacement;
        composition.mark = (!marked.is_empty()).then(|| (marked.into(), selection));
        Ok(())
    }

    /// Commits once as a single undo unit. An explicit replacement is document-relative.
    pub fn commit_ime(
        &mut self,
        session: ImeSession,
        text: &str,
        replacement: Option<VersionedRange>,
    ) -> Result<bool, TextError> {
        let range = self.native_range(session, replacement)?;
        let changed = self.replace(range, text)?;
        self.composition = None;
        Ok(changed)
    }

    pub fn cancel_ime(&mut self, session: ImeSession) -> Result<(), TextError> {
        self.check_session(session)?;
        self.composition = None;
        Ok(())
    }

    pub fn context(
        &self,
        session: ImeSession,
        max_bytes: usize,
    ) -> Result<SurroundingText<'_>, TextError> {
        self.check_session(session)?;
        self.surrounding_snapshot(max_bytes)
    }

    pub(crate) fn permits_surrounding(&self) -> bool {
        self.options.allow_context
    }

    /// Protocol adapters may read a bounded committed snapshot without opening
    /// an IME transaction that would block ordinary caret movement and typing.
    pub(crate) fn surrounding_snapshot(
        &self,
        max_bytes: usize,
    ) -> Result<SurroundingText<'_>, TextError> {
        if !self.permits_surrounding() {
            return Err(TextError::ContextUnavailable);
        }
        let selection = self.selection.range();
        let spare = max_bytes
            .checked_sub(selection.end - selection.start)
            .ok_or(TextError::LimitExceeded { maximum: max_bytes })?;
        let after = selection
            .end
            .saturating_add(spare - spare / 2)
            .min(self.text.len());
        let base = after.saturating_sub(max_bytes);
        let base = self.text.ceil_char_boundary(base);
        let end = self.text.floor_char_boundary(after);
        Ok(SurroundingText {
            text: &self.text[base..end],
            base,
            selection: ByteRange {
                start: selection.start - base,
                end: selection.end - base,
            },
            revision: self.revision,
        })
    }

    pub fn display(&self) -> TextDisplay<'_> {
        if let Some(composition) = &self.composition
            && let Some((marked, selection)) = &composition.mark
        {
            let replaced = composition.replacement;
            let caret = selection.map(|range| replaced.start + range.end);
            let selection = selection.unwrap_or(ByteRange { start: 0, end: 0 });
            TextDisplay {
                before: &self.text[..replaced.start],
                marked,
                after: &self.text[replaced.end..],
                caret,
                selection: ByteRange {
                    start: replaced.start + selection.start,
                    end: replaced.start + selection.end,
                },
            }
        } else {
            TextDisplay {
                before: &self.text,
                marked: "",
                after: "",
                caret: Some(self.selection.caret),
                selection: self.selection.range(),
            }
        }
    }

    fn native_range(
        &self,
        session: ImeSession,
        replacement: Option<VersionedRange>,
    ) -> Result<ByteRange, TextError> {
        self.check_session(session)?;
        if let Some(replacement) = replacement {
            if replacement.revision != self.revision {
                return Err(TextError::StaleRevision);
            }
            replacement.range.checked(&self.text)?;
            Ok(replacement.range)
        } else {
            Ok(self.composition.as_ref().unwrap().replacement)
        }
    }

    fn require_idle(&self) -> Result<(), TextError> {
        if self.composition.is_some() {
            Err(TextError::CompositionActive)
        } else {
            Ok(())
        }
    }

    fn check_session(&self, session: ImeSession) -> Result<(), TextError> {
        if self
            .composition
            .as_ref()
            .is_some_and(|composition| composition.session == session)
        {
            Ok(())
        } else {
            Err(TextError::StaleSession)
        }
    }

    fn next_revision(&self) -> Result<Revision, TextError> {
        self.revision
            .generation
            .checked_add(1)
            .map(|generation| Revision {
                generation,
                ..self.revision
            })
            .ok_or(TextError::CounterExhausted)
    }

    fn record_document_revision(&mut self, revision: Revision) {
        self.revision = revision;
        #[cfg(feature = "text-widgets")]
        {
            self.last_document_edit = revision.generation;
        }
    }

    fn neighbor(&self, direction: Direction) -> usize {
        let position = self.selection.caret;
        match direction {
            Direction::Backward => self
                .text
                .grapheme_indices(true)
                .rev()
                .find(|&(index, _)| index < position)
                .map_or(0, |(index, _)| index),
            Direction::Forward => self
                .text
                .grapheme_indices(true)
                .find(|&(index, _)| index > position)
                .map_or(self.text.len(), |(index, _)| index),
        }
    }

    fn select(&mut self, selection: Selection) -> Result<bool, TextError> {
        if self.selection == selection {
            return Ok(false);
        }
        selection.range().checked(&self.text)?;
        for index in [selection.anchor, selection.caret] {
            if self.grapheme_at_or_after(index) != index {
                return Err(TextError::NotGraphemeBoundary { index });
            }
        }
        self.revision = self.next_revision()?;
        self.selection = selection;
        Ok(true)
    }

    fn grapheme_at_or_after(&self, index: usize) -> usize {
        self.text
            .grapheme_indices(true)
            .find(|&(start, _)| start >= index)
            .map_or(self.text.len(), |(start, _)| start)
    }

    fn change_limit(
        &self,
        range: ByteRange,
        value: &str,
    ) -> Result<std::ops::Range<usize>, TextError> {
        let range = range.checked(&self.text)?;
        let maximum = self.options.max_document_bytes;
        if value.len() > maximum - (self.text.len() - range.len()) {
            return Err(TextError::LimitExceeded { maximum });
        }
        validate(value, self.options.mode, maximum)?;
        Ok(range)
    }

    fn replace(&mut self, range: ByteRange, value: &str) -> Result<bool, TextError> {
        let range = self.change_limit(range, value)?;
        let caret = range.start + value.len();
        if self.text[range.clone()] == *value {
            return self.select(Selection::collapsed(self.grapheme_at_or_after(caret)));
        }
        let revision = self.next_revision()?;
        let removed = self.text[range.clone()].to_string();
        let start = range.start;
        self.text.replace_range(range, value);
        let after = Selection::collapsed(self.grapheme_at_or_after(caret));
        let change = Change {
            start,
            removed,
            inserted: value.into(),
            before: self.selection,
            after,
        };
        self.selection = after;
        self.record_document_revision(revision);
        self.record(change);
        Ok(true)
    }

    fn record(&mut self, change: Change) {
        self.undo_bytes -= self.redo.drain(..).map(|edit| edit.cost()).sum::<usize>();
        let cost = change.cost();
        if self.options.undo_entries == 0 || cost > self.options.undo_bytes {
            // A nonundoable edit is a barrier: older coordinates cannot be replayed over it.
            self.undo.clear();
            self.undo_bytes = 0;
            return;
        }
        while self.undo.len() >= self.options.undo_entries
            || self.undo_bytes > self.options.undo_bytes - cost
        {
            self.undo_bytes -= self.undo.pop_front().unwrap().cost();
        }
        self.undo.push_back(change);
        self.undo_bytes += cost;
    }

    fn replay(&mut self, redo: bool) -> Result<bool, TextError> {
        if if redo {
            self.redo.is_empty()
        } else {
            self.undo.is_empty()
        } {
            return Ok(false);
        }
        let revision = self.next_revision()?;
        if redo {
            let change = self.redo.pop().unwrap();
            self.text.replace_range(
                change.start..change.start + change.removed.len(),
                &change.inserted,
            );
            self.selection = change.after;
            self.undo.push_back(change);
        } else {
            let change = self.undo.pop_back().unwrap();
            self.text.replace_range(
                change.start..change.start + change.inserted.len(),
                &change.removed,
            );
            self.selection = change.before;
            self.redo.push(change);
        }
        self.record_document_revision(revision);
        Ok(true)
    }
}

fn validate(text: &str, mode: TextMode, maximum: usize) -> Result<(), TextError> {
    if text.len() > maximum {
        return Err(TextError::LimitExceeded { maximum });
    }
    if text
        .chars()
        .any(|ch| ch.is_control() && !(mode == TextMode::MultiLine && matches!(ch, '\n' | '\t')))
    {
        return Err(TextError::InvalidCharacter);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
