use std::fmt;

use super::{Edit, TextEditor, TextError};

/// Desktop services implement this boundary. The editor does not access the OS globally.
pub trait TextClipboard {
    type Error;
    fn read_text(&mut self) -> Result<Option<String>, Self::Error>;
    fn write_text(&mut self, text: &str) -> Result<(), Self::Error>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardAction {
    Copy,
    Cut,
    Paste,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ClipboardError<E> {
    Editor(TextError),
    Service(E),
}

impl<E: fmt::Debug> fmt::Display for ClipboardError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
impl<E: std::error::Error + 'static> std::error::Error for ClipboardError<E> {}

impl TextEditor {
    /// Cut changes the document only after a successful write. Paste normalizes CRLF/CR
    /// to LF, then applies the editor's single-line or multiline policy.
    pub fn clipboard<C: TextClipboard>(
        &mut self,
        action: ClipboardAction,
        clipboard: &mut C,
    ) -> Result<bool, ClipboardError<C::Error>> {
        self.require_idle().map_err(ClipboardError::Editor)?;
        match action {
            ClipboardAction::Copy | ClipboardAction::Cut => {
                let range = self.selection.range();
                if range.start == range.end {
                    return Ok(false);
                }
                if action == ClipboardAction::Cut {
                    self.next_revision().map_err(ClipboardError::Editor)?;
                }
                clipboard
                    .write_text(&self.text[range.start..range.end])
                    .map_err(ClipboardError::Service)?;
                if action == ClipboardAction::Cut {
                    self.replace(range, "").map_err(ClipboardError::Editor)
                } else {
                    Ok(true)
                }
            }
            ClipboardAction::Paste => {
                let Some(text) = clipboard.read_text().map_err(ClipboardError::Service)? else {
                    return Ok(false);
                };
                if text.is_empty() {
                    return Ok(false);
                }
                let text = text.replace("\r\n", "\n").replace('\r', "\n");
                self.apply(Edit::Insert(&text))
                    .map_err(ClipboardError::Editor)
            }
        }
    }
}
