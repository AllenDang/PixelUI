use std::{
    fmt,
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
};

use super::{Edit, TextEditor, TextError};

/// Desktop services implement this boundary. The editor does not access the OS globally.
pub trait TextClipboard {
    type Error;
    fn read_text(&mut self) -> Result<Option<String>, Self::Error>;
    fn write_text(&mut self, text: &str) -> Result<(), Self::Error>;

    /// Publish text for a cut. Synchronous backends confirm by default;
    /// asynchronous backends may return a pending publication instead.
    fn publish_text(&mut self, text: &str) -> Result<ClipboardWrite, Self::Error> {
        self.write_text(text).map(|()| ClipboardWrite(None))
    }
}

/// Whether a clipboard publication was accepted. `None` is still pending.
pub struct ClipboardWrite(Option<Arc<AtomicU8>>);

impl ClipboardWrite {
    pub fn confirmed(&self) -> Option<bool> {
        match self.0.as_ref().map(|state| state.load(Ordering::Acquire)) {
            Some(0) => None,
            Some(2) => Some(false),
            _ => Some(true),
        }
    }

    #[cfg(all(
        target_os = "linux",
        feature = "desktop-services",
        feature = "text-widgets"
    ))]
    pub(crate) fn is_synchronous(&self) -> bool {
        self.0.is_none()
    }

    #[cfg(all(
        feature = "desktop-services",
        any(target_os = "linux", all(test, feature = "text-widgets"))
    ))]
    pub(crate) fn pending() -> (Self, PendingClipboardWrite) {
        let state = Arc::new(AtomicU8::new(0));
        (Self(Some(state.clone())), PendingClipboardWrite(state))
    }
}

#[cfg(all(
    feature = "desktop-services",
    any(target_os = "linux", all(test, feature = "text-widgets"))
))]
pub(crate) struct PendingClipboardWrite(Arc<AtomicU8>);

#[cfg(all(
    feature = "desktop-services",
    any(target_os = "linux", all(test, feature = "text-widgets"))
))]
impl PendingClipboardWrite {
    pub(crate) fn resolve(&self, accepted: bool) {
        let _ = self.0.compare_exchange(
            0,
            if accepted { 1 } else { 2 },
            Ordering::AcqRel,
            Ordering::Acquire,
        );
    }

    #[cfg(all(target_os = "linux", feature = "text-widgets"))]
    pub(crate) fn matches(&self, write: &ClipboardWrite) -> bool {
        write
            .0
            .as_ref()
            .is_some_and(|state| Arc::ptr_eq(&self.0, state))
    }
}

#[cfg(all(
    feature = "desktop-services",
    any(target_os = "linux", all(test, feature = "text-widgets"))
))]
impl Drop for PendingClipboardWrite {
    fn drop(&mut self) {
        self.resolve(false);
    }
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
    #[cfg(all(feature = "desktop-services", feature = "text-widgets"))]
    pub(crate) fn cut_text(&self) -> Result<Option<&str>, TextError> {
        self.require_idle()?;
        let range = self.selection.range();
        if range.start == range.end {
            return Ok(None);
        }
        self.next_revision()?;
        Ok(Some(&self.text[range.start..range.end]))
    }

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
                let text = &self.text[range.start..range.end];
                if action == ClipboardAction::Cut {
                    self.next_revision().map_err(ClipboardError::Editor)?;
                    let published = clipboard
                        .publish_text(text)
                        .map_err(ClipboardError::Service)?;
                    if published.confirmed() == Some(true) {
                        self.replace(range, "").map_err(ClipboardError::Editor)
                    } else {
                        Ok(false)
                    }
                } else {
                    clipboard
                        .write_text(text)
                        .map_err(ClipboardError::Service)?;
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
