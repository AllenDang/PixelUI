//! Real asynchronous Open/Save sheets attached to the originating AppKit window.
use super::{drops::url_path, view::wake};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2_app_kit::{NSModalResponse, NSModalResponseOK, NSOpenPanel, NSSavePanel, NSWindow};
use objc2_foundation::{MainThreadMarker, NSString};
use pixelui::desktop::{DialogId, FileChoice, FileDialog};
use std::{cell::Cell, rc::Rc};

pub(super) struct Sheet {
    id: DialogId,
    panel: Retained<NSSavePanel>,
    response: Rc<Cell<Option<NSModalResponse>>>,
}

impl Sheet {
    pub(super) fn begin(
        mtm: MainThreadMarker,
        parent: &NSWindow,
        id: DialogId,
        dialog: FileDialog,
    ) -> Self {
        let response = Rc::new(Cell::new(None));
        let finished = response.clone();
        let handler = RcBlock::new(move |code: NSModalResponse| {
            finished.set(Some(code));
            if let Some(mtm) = MainThreadMarker::new() {
                wake(mtm);
            }
        });
        // SAFETY: all panel operations are on the AppKit main thread. Cocoa
        // copies the completion block, which owns only its shared response cell.
        let panel = unsafe {
            let panel = match dialog {
                FileDialog::Open { title } => {
                    let panel = NSOpenPanel::openPanel(mtm);
                    panel.setCanChooseFiles(true);
                    panel.setCanChooseDirectories(false);
                    panel.setAllowsMultipleSelection(false);
                    panel.setTitle(Some(&NSString::from_str(&title)));
                    Retained::into_super(panel)
                }
                FileDialog::Save {
                    title,
                    suggested_name,
                } => {
                    let panel = NSSavePanel::savePanel(mtm);
                    panel.setTitle(Some(&NSString::from_str(&title)));
                    panel.setNameFieldStringValue(&NSString::from_str(&suggested_name));
                    panel
                }
                FileDialog::Options { .. } => {
                    unreachable!("experimental shell does not advertise dialog options")
                }
            };
            panel.beginSheetModalForWindow_completionHandler(parent, &handler);
            panel
        };
        Self {
            id,
            panel,
            response,
        }
    }

    pub(super) fn take(&self) -> Option<(DialogId, FileChoice)> {
        let response = self.response.take()?;
        // SAFETY: only query the final selected URL after AppKit reports success.
        let selected = unsafe {
            (response == NSModalResponseOK)
                .then(|| self.panel.URL())
                .flatten()
        };
        Some((
            self.id,
            selected
                .as_deref()
                .and_then(url_path)
                .map_or(FileChoice::NoSelection, FileChoice::Selected),
        ))
    }
}
