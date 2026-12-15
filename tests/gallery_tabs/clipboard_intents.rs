//! Gallery clipboard commands with an injected in-memory clipboard.
use super::Gallery;
use accesskit::Role;
use pixelui::{
    desktop::DesktopError,
    input::{Input, Phase, PointerButton},
    raster::ExtentPx,
    scene::PointPx,
    text::TextClipboard,
};

#[derive(Default)]
struct Clipboard {
    value: Option<String>,
    deny_write: bool,
    reads: usize,
    writes: Vec<String>,
}

impl TextClipboard for Clipboard {
    type Error = DesktopError;

    fn read_text(&mut self) -> Result<Option<String>, DesktopError> {
        self.reads += 1;
        Ok(self.value.clone())
    }

    fn write_text(&mut self, text: &str) -> Result<(), DesktopError> {
        self.writes.push(text.to_owned());
        if self.deny_write {
            return Err(DesktopError::ClipboardUnavailable);
        }
        self.value = Some(text.to_owned());
        Ok(())
    }
}

#[test]
fn desktop_clipboard_reports_unicode_success_denied_copy_and_empty_paste() {
    let mut app = Gallery::new();
    app.frame
        .resize(
            ExtentPx {
                width: 840,
                height: 620,
            },
            1.,
        )
        .unwrap();
    app.click(Role::Tab, "Desktop");
    let mut clipboard = Clipboard::default();
    let click = |app: &mut Gallery, clipboard: &mut Clipboard, label| {
        let bounds = app.bounds(label);
        app.send(Input::PointerMoved {
            position: PointPx {
                x: ((bounds.x0 + bounds.x1) / 2.) as i32,
                y: ((bounds.y0 + bounds.y1) / 2.) as i32,
            },
        });
        for phase in [Phase::Pressed, Phase::Released] {
            app.frame
                .input(
                    Input::PointerButton {
                        button: PointerButton::Primary,
                        phase,
                    },
                    false,
                )
                .unwrap();
            app.dispatch_pending(Some(clipboard));
        }
    };
    click(&mut app, &mut clipboard, "Copy 前橋後");
    assert_eq!(clipboard.value.as_deref(), Some("前橋後"));
    assert!(app.has("Copied 前橋後"));
    click(&mut app, &mut clipboard, "Paste text");
    assert!(app.has("Pasted: 前橋後"));

    clipboard.deny_write = true;
    clipboard.value = Some("previous clipboard value".into());
    click(&mut app, &mut clipboard, "Copy 前橋後");
    assert_eq!(clipboard.value.as_deref(), Some("previous clipboard value"));
    assert!(app.has("Clipboard unavailable"));

    clipboard.value = None;
    click(&mut app, &mut clipboard, "Paste text");
    assert!(app.has("No text pasted"));
    clipboard.value = Some("界".into());
    click(&mut app, &mut clipboard, "Paste text");
    assert!(app.has("Pasted: 前橋後界"));
    assert_eq!(clipboard.reads, 3);
    assert_eq!(clipboard.writes, ["前橋後", "前橋後"]);
}
