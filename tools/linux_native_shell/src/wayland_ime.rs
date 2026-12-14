//! Development-only text-input-v3 transport. One object for the native seat;
//! editors and retained marks are scoped to the entered surface.

#[cfg(feature = "widget-probe")]
mod widget;
#[cfg(feature = "widget-probe")]
pub(crate) use widget::WidgetNative;

use crate::Result;
#[cfg(feature = "shell-fixtures")]
use crate::{PEER_TITLE, TITLE};
use pixelui::text::{ByteRange, Revision, TextEditor, VersionedRange};
#[cfg(feature = "shell-fixtures")]
use pixelui::{
    input::{Key, Shortcut},
    text::{Edit, ImeSession, TextOptions},
};
use wayland_protocols::wp::text_input::zv3::client::zwp_text_input_v3::{
    ChangeCause, ContentHint, ContentPurpose, Event, ZwpTextInputV3,
};

const CONTEXT_BYTES: usize = 4000;
const MARK_BYTES: usize = 4096;

fn in_session(serial: u32, enabled_at: u32, current: u32) -> bool {
    serial.wrapping_sub(enabled_at) <= current.wrapping_sub(enabled_at)
}

#[derive(Default)]
struct Batch {
    mark: Option<(String, i32, i32)>,
    commit: Option<String>,
    delete: (u32, u32),
}

impl Batch {
    fn stage(&mut self, event: Event) -> Option<Event> {
        match event {
            Event::PreeditString {
                text,
                cursor_begin,
                cursor_end,
            } => self.mark = text.map(|mark| (mark, cursor_begin, cursor_end)),
            Event::CommitString { text } => self.commit = text,
            Event::DeleteSurroundingText {
                before_length,
                after_length,
            } => self.delete = (before_length, after_length),
            other => return Some(other),
        }
        None
    }

    fn checked_mark(&self) -> Result<(&str, Option<ByteRange>)> {
        let (mark, left, right) = self
            .mark
            .as_ref()
            .map_or(("", 0, 0), |(mark, left, right)| {
                (mark.as_str(), *left, *right)
            });
        if mark.len() > MARK_BYTES || mark.chars().any(char::is_control) {
            return Err("invalid Wayland preedit text".into());
        }
        let cursor = if left == -1 && right == -1 {
            None
        } else {
            let start = usize::try_from(left.min(right))?;
            let end = usize::try_from(left.max(right))?;
            if !mark.is_char_boundary(start) || !mark.is_char_boundary(end) {
                return Err("Wayland preedit cursor is outside UTF-8 boundaries".into());
            }
            Some(ByteRange { start, end })
        };
        Ok((mark, cursor))
    }
}

#[derive(Clone, Copy)]
struct Snapshot {
    serial: u32,
    range: ByteRange,
    revision: Revision,
}

impl Snapshot {
    fn replacement(
        self,
        editor: &TextEditor,
        (before, after): (u32, u32),
    ) -> Result<VersionedRange> {
        if self.revision != editor.revision() {
            return Err("cannot attribute deletion to current surrounding text".into());
        }
        let selection = editor.selection().range();
        let start = selection
            .start
            .checked_sub(before as usize)
            .ok_or("deletion before document")?;
        let end = selection
            .end
            .checked_add(after as usize)
            .ok_or("deletion extent overflow")?;
        if start < self.range.start
            || end > self.range.end
            || !editor.text().is_char_boundary(start)
            || !editor.text().is_char_boundary(end)
        {
            return Err("deletion outside advertised UTF-8 surrounding text".into());
        }
        Ok(VersionedRange {
            revision: self.revision,
            range: ByteRange { start, end },
        })
    }
}

#[cfg(feature = "shell-fixtures")]
struct Document {
    editor: TextEditor,
    session: Option<ImeSession>,
    sent: Option<Snapshot>,
}
#[cfg(feature = "shell-fixtures")]
impl Document {
    fn new(initial: String) -> Result<Self> {
        Ok(Self {
            editor: TextEditor::new(
                TextOptions {
                    max_preedit_bytes: MARK_BYTES,
                    ..TextOptions::default()
                },
                initial,
            )?,
            session: None,
            sent: None,
        })
    }
    fn enter(&mut self) -> Result<()> {
        self.leave()?;
        self.session = Some(self.editor.begin_ime()?);
        Ok(())
    }
    fn leave(&mut self) -> Result<()> {
        if let Some(session) = self.session.take() {
            self.editor.cancel_ime(session)?;
        }
        self.sent = None;
        Ok(())
    }
    fn context(&mut self, serial: u32) -> Result<(String, i32, i32)> {
        let session = self.session.ok_or("no text-input-v3 session")?;
        let ctx = self.editor.context(session, CONTEXT_BYTES)?;
        let selection = self.editor.selection();
        let range = ByteRange {
            start: ctx.base,
            end: ctx.base + ctx.text.len(),
        };
        let caret = (selection.caret - ctx.base) as i32;
        let anchor = (selection.anchor - ctx.base) as i32;
        self.sent = Some(Snapshot {
            serial,
            range,
            revision: ctx.revision,
        });
        Ok((ctx.text.into(), caret, anchor))
    }
    fn replacement(
        &self,
        serial: u32,
        (before, after): (u32, u32),
    ) -> Result<Option<VersionedRange>> {
        if before == 0 && after == 0 {
            return Ok(None);
        }
        let reference = self
            .sent
            .filter(|s| s.serial == serial)
            .ok_or("cannot attribute deletion to current surrounding text")?;
        reference
            .replacement(&self.editor, (before, after))
            .map(Some)
    }
    fn apply(&mut self, serial: u32, batch: Batch) -> Result<bool> {
        let session = self.session.ok_or("text batch without focus")?;
        let replacement = self.replacement(serial, batch.delete)?;
        let (mark, cursor) = batch.checked_mark()?;
        let commit = batch.commit.as_deref().unwrap_or("");
        let changed = if replacement.is_some() || !commit.is_empty() {
            let changed = self.editor.commit_ime(session, commit, replacement)?;
            self.session = Some(self.editor.begin_ime()?);
            changed
        } else {
            false
        };
        self.editor.preedit(
            self.session.ok_or("no composition session")?,
            mark,
            cursor,
            None,
        )?;
        Ok(changed)
    }
    fn undo(&mut self) -> Result<bool> {
        if !self.editor.display().marked.is_empty() {
            return Ok(false);
        }
        let sent = self.sent;
        self.leave()?;
        let changed = self.editor.apply(Edit::Undo)?;
        self.enter()?;
        if !changed {
            self.sent = sent;
        }
        Ok(changed)
    }
}

#[cfg(feature = "shell-fixtures")]
pub(crate) struct Native {
    input: ZwpTextInputV3,
    owner: Option<usize>,
    serial: u32,
    enable_serial: u32,
    documents: [Document; 2],
    batch: Batch,
    needs_sync: bool,
}
#[cfg(feature = "shell-fixtures")]
impl Native {
    pub fn new(input: ZwpTextInputV3) -> Result<Self> {
        Ok(Self {
            input,
            owner: None,
            serial: 0,
            enable_serial: 0,
            documents: [Document::new(String::new())?, Document::new(String::new())?],
            batch: Batch::default(),
            needs_sync: false,
        })
    }
    fn commit(&mut self) {
        self.serial = self.serial.wrapping_add(1);
        self.input.commit();
    }
    fn sync(&mut self, id: usize, cause: ChangeCause) -> Result<()> {
        let (text, caret, anchor) = self.documents[id].context(self.serial.wrapping_add(1))?;
        self.input.set_text_change_cause(cause);
        self.input.set_surrounding_text(text, caret, anchor);
        self.input.set_cursor_rectangle(8, 8, 1, 18);
        self.commit();
        self.needs_sync = false;
        Ok(())
    }
    fn label(id: usize) -> &'static str {
        [TITLE, PEER_TITLE][id]
    }
    fn start(&mut self, id: usize) -> Result<()> {
        self.documents[id].enter()?;
        self.owner = Some(id);
        self.input.enable();
        self.input
            .set_content_type(ContentHint::None, ContentPurpose::Normal);
        self.sync(id, ChangeCause::Other)?;
        self.enable_serial = self.serial;
        Ok(())
    }
    pub fn leave(&mut self, id: usize) -> Result<()> {
        if self.owner == Some(id) {
            self.owner = None;
            self.batch = Batch::default();
            self.needs_sync = false;
            self.documents[id].leave()?;
            self.input.disable();
            self.commit();
        }
        Ok(())
    }
    pub fn event(&mut self, event: Event, surface: Option<usize>) -> Result<()> {
        let event = if self.owner.is_some() {
            let Some(event) = self.batch.stage(event) else {
                return Ok(());
            };
            event
        } else {
            event
        };
        match event {
            Event::Enter { .. } => {
                if let Some(old) = self.owner {
                    self.leave(old)?;
                }
                if let Some(new) = surface {
                    self.start(new)?;
                }
            }
            Event::Leave { .. } => {
                if let Some(old) = surface {
                    self.leave(old)?;
                }
            }
            _ if self.owner.is_none() => (),
            Event::Done { serial } => {
                let batch = std::mem::take(&mut self.batch);
                let Some(id) = self.owner else {
                    return Ok(());
                };
                // Results older than this surface's enable cannot be attributed
                // to it. Mismatches *within* the session still apply edits but
                // do not publish state back to the compositor.
                if !in_session(serial, self.enable_serial, self.serial) {
                    return Ok(());
                }
                let document = &mut self.documents[id];
                let had_mark = !document.editor.display().marked.is_empty();
                if document.apply(serial, batch)? {
                    println!(
                        "Wayland IME {}: {:?}",
                        Self::label(id),
                        document.editor.text()
                    );
                    self.needs_sync = true;
                }
                let mark = document.editor.display().marked;
                if had_mark || !mark.is_empty() {
                    println!("Wayland mark {}: {mark:?}", Self::label(id));
                }
                if self.needs_sync && serial == self.serial {
                    self.sync(id, ChangeCause::InputMethod)?;
                }
            }
            _ => (),
        }
        Ok(())
    }
    pub fn keyboard(&mut self, id: usize, key: Key) -> Result<bool> {
        if self.owner != Some(id) {
            return Ok(key == Key::Escape);
        }
        if let Key::Command(chord) = key
            && Some(chord) == Shortcut::new('z', false)
        {
            let document = &mut self.documents[id];
            if document.undo()? {
                println!(
                    "Wayland IME {}: {:?}",
                    Self::label(id),
                    document.editor.text()
                );
                self.sync(id, ChangeCause::Other)?;
            }
            return Ok(true);
        }
        if key == Key::Escape {
            if !self.documents[id].editor.display().marked.is_empty() {
                self.leave(id)?;
                self.start(id)?;
            }
            return Ok(true);
        }
        Ok(false)
    }
}
#[cfg(feature = "shell-fixtures")]
impl Drop for Native {
    fn drop(&mut self) {
        self.input.destroy();
    }
}

#[cfg(all(test, feature = "shell-fixtures"))]
mod tests {
    use super::*;

    #[test]
    fn old_and_unissued_batches_do_not_cross_focus_epochs() {
        assert!(!in_session(5, 6, 7));
        assert!(in_session(6, 6, 7));
        assert!(!in_session(8, 6, 7));
        assert!(in_session(0, u32::MAX, 1));
        assert!(!in_session(u32::MAX - 1, u32::MAX, 1));
    }

    #[test]
    fn a_done_batch_replaces_utf8_neighbours_in_one_undo() {
        let mut document = Document::new("Aé前".into()).unwrap();
        document.enter().unwrap();
        assert_eq!(document.context(3).unwrap().1, 6);
        assert!(
            document
                .apply(
                    3,
                    Batch {
                        commit: Some("你好".into()),
                        delete: (5, 0),
                        mark: Some(("a".into(), 1, 1)),
                    }
                )
                .unwrap()
        );
        assert_eq!(document.editor.text(), "A你好");
        assert_eq!(document.editor.display().marked, "a");
        document.apply(4, Batch::default()).unwrap();
        assert!(document.undo().unwrap());
        assert_eq!(document.editor.text(), "Aé前");
    }

    #[test]
    fn invalid_or_unattributed_delete_keeps_existing_text() {
        let mut document = Document::new("é".into()).unwrap();
        document.enter().unwrap();
        document.context(1).unwrap();
        for (serial, before) in [(2, 2), (1, 1)] {
            assert!(
                document
                    .apply(
                        serial,
                        Batch {
                            delete: (before, 0),
                            commit: Some("bad".into()),
                            mark: None
                        }
                    )
                    .is_err()
            );
            assert_eq!(document.editor.text(), "é");
        }
        document.leave().unwrap();
        assert!(document.apply(1, Batch::default()).is_err());
    }
}
