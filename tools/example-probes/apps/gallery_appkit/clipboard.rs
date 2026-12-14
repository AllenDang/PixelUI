//! Text-only selection through the system pasteboard. Limits live in DesktopAccess.
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
use objc2_foundation::{MainThreadMarker, NSString};
use pixelui::{desktop::DesktopError, text::TextClipboard};

pub(super) struct Pasteboard(pub(super) MainThreadMarker);

impl TextClipboard for Pasteboard {
    type Error = DesktopError;

    fn read_text(&mut self) -> Result<Option<String>, DesktopError> {
        let _main_thread = self.0;
        // SAFETY: access is scoped to an AppKit main-thread callback, and the
        // NSString is retained until Rust has copied its contents.
        Ok(unsafe {
            NSPasteboard::generalPasteboard()
                .stringForType(NSPasteboardTypeString)
                .map(|text| text.to_string())
        })
    }

    fn write_text(&mut self, text: &str) -> Result<(), DesktopError> {
        let _main_thread = self.0;
        let text = NSString::from_str(text);
        // SAFETY: only OS-owned plain text is offered; Cocoa retains it before return.
        unsafe {
            let board = NSPasteboard::generalPasteboard();
            board.clearContents();
            if board.setString_forType(&text, NSPasteboardTypeString) {
                Ok(())
            } else {
                Err(DesktopError::ClipboardTransfer)
            }
        }
    }
}
