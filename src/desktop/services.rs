//! Window-scoped desktop operations without platform handles in the public API.

use std::{fmt, path::PathBuf};

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

use crate::{
    text::{ClipboardWrite, TextClipboard},
    widgets::{WidgetError, WidgetMessage},
};

#[cfg(feature = "text-widgets")]
pub(super) mod clipboard_cut;

#[cfg(target_os = "linux")]
mod transfer;
#[cfg(target_os = "linux")]
pub(super) mod wayland;

const CLIPBOARD_MAX_BYTES: usize = 1_048_576;

#[cfg(all(
    feature = "linux-native-shell-experiment",
    target_os = "linux",
    target_env = "gnu"
))]
pub fn native_x11_drop_paths(payload: &[u8]) -> Vec<PathBuf> {
    if payload.len() <= CLIPBOARD_MAX_BYTES {
        transfer::file_paths(payload).collect()
    } else {
        Vec::new()
    }
}

/// Decode one local portal URI without treating it as a drop list or losing
/// bytes that are not UTF-8. The experimental transport owns its reply buffer.
#[cfg(all(
    feature = "linux-native-shell-experiment",
    target_os = "linux",
    target_env = "gnu"
))]
pub fn native_portal_file_uri(uri: &[u8]) -> Option<PathBuf> {
    (uri.len() <= CLIPBOARD_MAX_BYTES).then_some(())?;
    transfer::local_file_uri(uri)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DialogId(pub u32);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileDialog {
    Open {
        title: String,
    },
    Save {
        title: String,
        suggested_name: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileChoice {
    Selected(PathBuf),
    /// No path was selected. The platform picker does not distinguish cancellation from service failure.
    NoSelection,
}

/// A native drop can arrive without preceding hover events. In particular,
/// the Wayland adapter reports local paths on copy-style drops, not hover.
/// Handle `Dropped` independently. PixelUI does not open or copy the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileEvent {
    Hovered(PathBuf),
    HoverEnded,
    Dropped(PathBuf),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DesktopEvent {
    Widget(WidgetMessage),
    File(FileEvent),
    DialogComplete { id: DialogId, choice: FileChoice },
}

#[derive(Debug)]
pub enum DesktopError {
    UnsupportedClipboard,
    ClipboardUnavailable,
    ClipboardTransfer,
    InvalidClipboardText,
    ClipboardLimit { max_bytes: usize },
    InvalidDialogOptions,
    DialogPending,
    InvalidWindowSize,
    WindowPending,
    Widget(WidgetError),
}

impl fmt::Display for DesktopError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for DesktopError {}
impl From<WidgetError> for DesktopError {
    fn from(error: WidgetError) -> Self {
        Self::Widget(error)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capabilities {
    /// A native backend adapter exists, not a guarantee that the selection service is running.
    pub text_clipboard: bool,
    /// A native drop adapter exists, not a guarantee that every external URI maps to a local file.
    /// Does not imply hover support (or require hover before `Dropped`).
    pub file_drop: bool,
}

impl Capabilities {
    pub(super) fn for_window(window: &Window) -> Self {
        let supported = window.window_handle().is_ok_and(|handle| {
            matches!(
                handle.as_raw(),
                RawWindowHandle::AppKit(_)
                    | RawWindowHandle::Win32(_)
                    | RawWindowHandle::Xlib(_)
                    | RawWindowHandle::Xcb(_)
            )
        });
        Self {
            text_clipboard: supported,
            file_drop: supported,
        }
    }
}

pub(super) type PendingDialog = (DialogId, FileDialog);

// Callback output is retained data. The runner is responsible for attaching
// its native window, presenter, and accessibility adapter after dispatch.
pub(super) struct PendingWindow {
    pub(super) window: super::WidgetWindow,
    pub(super) handler: Box<super::DesktopCallback>,
}

pub(super) type Selection<'a> = &'a mut dyn TextClipboard<Error = DesktopError>;

pub(super) struct SystemClipboard<'a>(pub(super) &'a mut Option<arboard::Clipboard>);

impl SystemClipboard<'_> {
    fn owner(&mut self) -> Result<&mut arboard::Clipboard, DesktopError> {
        if self.0.is_none() {
            *self.0 =
                Some(arboard::Clipboard::new().map_err(|_| DesktopError::ClipboardUnavailable)?);
        }
        Ok(self.0.as_mut().expect("initialized clipboard owner"))
    }
}

impl TextClipboard for SystemClipboard<'_> {
    type Error = DesktopError;
    fn read_text(&mut self) -> Result<Option<String>, DesktopError> {
        match self.owner()?.get_text() {
            Ok(text) => Ok(Some(text)),
            Err(arboard::Error::ContentNotAvailable) => Ok(None),
            Err(_) => Err(DesktopError::ClipboardTransfer),
        }
    }
    fn write_text(&mut self, text: &str) -> Result<(), DesktopError> {
        self.owner()?
            .set_text(text.to_owned())
            .map_err(|_| DesktopError::ClipboardTransfer)
    }
}

#[cfg(target_os = "linux")]
pub(super) struct WaylandClipboard<'a>(
    pub(super) &'a mut wayland::WaylandServices,
    pub(super) winit::window::WindowId,
);

#[cfg(target_os = "linux")]
impl TextClipboard for WaylandClipboard<'_> {
    type Error = DesktopError;
    fn read_text(&mut self) -> Result<Option<String>, Self::Error> {
        self.0.read(self.1)
    }
    fn write_text(&mut self, text: &str) -> Result<(), Self::Error> {
        self.publish_text(text).map(|_| ())
    }
    fn publish_text(&mut self, text: &str) -> Result<ClipboardWrite, Self::Error> {
        self.0.write(self.1, text)
    }
}

/// Available only while dispatching a native desktop event. Clipboard ownership is
/// retained by the runner, not this short-lived value or the originating window.
pub struct DesktopAccess<'a> {
    pub(super) capabilities: Capabilities,
    pub(super) clipboard: Option<Selection<'a>>,
    pub(super) dialog: Option<PendingDialog>,
    pub(super) new_window: Option<Box<PendingWindow>>,
    pub(super) can_request: bool,
}

impl DesktopAccess<'_> {
    pub fn capabilities(&self) -> Capabilities {
        self.capabilities
    }

    /// Schedule a single parented modal request after the current handler returns.
    /// The completion is delivered to the originating window. It cannot queue another dialog.
    /// The ID is caller-assigned and local to the originating window. A path
    /// is a selection, not a read/write; `NoSelection` supplies no path.
    pub fn request_file(&mut self, id: DialogId, request: FileDialog) -> Result<(), DesktopError> {
        if !self.can_request || self.dialog.is_some() {
            return Err(DesktopError::DialogPending);
        }
        request.validate()?;
        self.dialog = Some((id, request));
        Ok(())
    }

    /// Queues one independent window and its scoped handler. The native window
    /// is created after this callback returns; closing it drops its handler.
    pub fn open_window(
        &mut self,
        window: super::WidgetWindow,
        on_event: impl FnMut(
            DesktopEvent,
            &mut crate::scene::Scene,
            &mut crate::widgets::Widgets,
            &mut DesktopAccess<'_>,
        ) -> Result<(), DesktopError>
        + 'static,
    ) -> Result<(), DesktopError> {
        if self.new_window.is_some() {
            return Err(DesktopError::WindowPending);
        }
        if window.view.options.width == 0 || window.view.options.height == 0 {
            return Err(DesktopError::InvalidWindowSize);
        }
        window.validate()?;
        self.new_window = Some(Box::new(PendingWindow {
            window,
            handler: Box::new(on_event),
        }));
        Ok(())
    }
}

impl TextClipboard for DesktopAccess<'_> {
    type Error = DesktopError;
    fn read_text(&mut self) -> Result<Option<String>, Self::Error> {
        let clipboard = self
            .clipboard
            .as_mut()
            .filter(|_| self.capabilities.text_clipboard)
            .ok_or(DesktopError::UnsupportedClipboard)?;
        let value = clipboard.read_text()?;
        if let Some(text) = &value {
            check_text(text)?;
        }
        Ok(value)
    }
    fn write_text(&mut self, text: &str) -> Result<(), Self::Error> {
        check_text(text)?;
        self.clipboard
            .as_mut()
            .filter(|_| self.capabilities.text_clipboard)
            .ok_or(DesktopError::UnsupportedClipboard)?
            .write_text(text)
    }
    fn publish_text(&mut self, text: &str) -> Result<ClipboardWrite, DesktopError> {
        check_text(text)?;
        self.clipboard
            .as_mut()
            .filter(|_| self.capabilities.text_clipboard)
            .ok_or(DesktopError::UnsupportedClipboard)?
            .publish_text(text)
    }
}

fn check_text(text: &str) -> Result<(), DesktopError> {
    if text.len() > CLIPBOARD_MAX_BYTES {
        return Err(DesktopError::ClipboardLimit {
            max_bytes: CLIPBOARD_MAX_BYTES,
        });
    }
    if text.contains('\0') {
        return Err(DesktopError::InvalidClipboardText);
    }
    Ok(())
}

impl super::WidgetPanel {
    pub(super) fn has_desktop_event(&self) -> bool {
        #[cfg(feature = "text-widgets")]
        if self.ime.clipboard.is_some() || self.ready_clipboard_cut() {
            return true;
        }
        self.pending.is_some()
    }

    pub(super) fn desktop_event(
        &mut self,
        scene: &mut crate::scene::Scene,
        file: Option<FileEvent>,
        access: &mut DesktopAccess<'_>,
    ) -> Option<DesktopEvent> {
        let event = file
            .map(DesktopEvent::File)
            .or_else(|| self.pending.take().map(DesktopEvent::Widget));
        #[cfg(feature = "text-widgets")]
        if self.pending.is_none() {
            if let Some((node, action)) = self.ime.clipboard.take() {
                // Superseding user clipboard commands cannot complete an older cut.
                self.cut = None;
                if scene.focus() == Some(node) {
                    if action == crate::text::ClipboardAction::Cut {
                        self.begin_clipboard_cut(scene, node, access);
                    } else if let Some(field) = self.widgets.text_field_mut(node) {
                        let before = field.editor().last_document_edit();
                        if field.clipboard(action, access).unwrap_or(false) {
                            self.edited(scene, node, before);
                        }
                    }
                }
            } else {
                self.finish_clipboard_cut(scene);
            }
            return event.or_else(|| self.pending.take().map(DesktopEvent::Widget));
        }
        #[cfg(not(feature = "text-widgets"))]
        let _ = (scene, access);
        event
    }
}

impl FileDialog {
    fn validate(&self) -> Result<(), DesktopError> {
        let (title, name) = match self {
            Self::Open { title } => (title, None),
            Self::Save {
                title,
                suggested_name,
            } => (title, Some(suggested_name)),
        };
        if title.len() > 256
            || title.chars().any(char::is_control)
            || name.is_some_and(|name| {
                name.is_empty()
                    || name.len() > 255
                    || matches!(name.as_str(), "." | "..")
                    || name
                        .chars()
                        .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':'))
            })
        {
            return Err(DesktopError::InvalidDialogOptions);
        }
        Ok(())
    }

    #[cfg(all(
        target_os = "linux",
        target_env = "gnu",
        feature = "linux-native-shell-experiment"
    ))]
    pub(super) fn choose(
        self,
        window: &(impl HasWindowHandle + raw_window_handle::HasDisplayHandle),
    ) -> FileChoice {
        let picker = rfd::FileDialog::new().set_parent(window);
        let path = match self {
            Self::Open { title } => picker.set_title(title).pick_file(),
            Self::Save {
                title,
                suggested_name,
            } => picker
                .set_title(title)
                .set_file_name(suggested_name)
                .save_file(),
        };
        path.map_or(FileChoice::NoSelection, FileChoice::Selected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scoped_clipboard_checks_both_directions_without_splitting_unicode() {
        struct Memory {
            input: std::collections::VecDeque<String>,
            written: Vec<String>,
        }
        impl TextClipboard for Memory {
            type Error = DesktopError;
            fn read_text(&mut self) -> Result<Option<String>, DesktopError> {
                Ok(self.input.pop_front())
            }
            fn write_text(&mut self, value: &str) -> Result<(), DesktopError> {
                self.written.push(value.to_owned());
                Ok(())
            }
        }
        let text = "前橋後 😀";
        let mut backend = Memory {
            input: [
                "nul\0tail".to_owned(),
                "é".repeat(CLIPBOARD_MAX_BYTES / 2 + 1),
                text.to_owned(),
            ]
            .into(),
            written: Vec::new(),
        };
        {
            let mut access = DesktopAccess {
                capabilities: Capabilities {
                    text_clipboard: true,
                    file_drop: false,
                },
                clipboard: Some(&mut backend),
                dialog: None,
                new_window: None,
                can_request: false,
            };
            assert!(matches!(
                access.read_text(),
                Err(DesktopError::InvalidClipboardText)
            ));
            assert!(matches!(
                access.read_text(),
                Err(DesktopError::ClipboardLimit { .. })
            ));
            assert_eq!(access.read_text().unwrap().as_deref(), Some(text));
            assert!(matches!(
                access.write_text("nul\0tail"),
                Err(DesktopError::InvalidClipboardText)
            ));
            access.write_text(text).unwrap();
        }
        assert_eq!(backend.written, [text]);
    }

    #[test]
    fn dialog_requests_validate_filenames_never_truncate_text_and_are_single_flight() {
        let mut access = DesktopAccess {
            capabilities: Capabilities {
                text_clipboard: false,
                file_drop: false,
            },
            clipboard: None,
            dialog: None,
            new_window: None,
            can_request: true,
        };
        assert!(matches!(
            access.read_text(),
            Err(DesktopError::UnsupportedClipboard)
        ));
        assert!(matches!(
            access.request_file(
                DialogId(1),
                FileDialog::Save {
                    title: "保存".into(),
                    suggested_name: "../前.txt".into(),
                }
            ),
            Err(DesktopError::InvalidDialogOptions)
        ));
        let request = FileDialog::Save {
            title: "保存".into(),
            suggested_name: "前橋後😀.txt".into(),
        };
        access.request_file(DialogId(2), request.clone()).unwrap();
        assert_eq!(
            access.dialog.as_ref(),
            Some(&(DialogId(2), request.clone()))
        );
        assert!(matches!(
            access.request_file(DialogId(3), request),
            Err(DesktopError::DialogPending)
        ));
        assert!(matches!(
            access.write_text("橋\0後"),
            Err(DesktopError::InvalidClipboardText)
        ));
        assert!(matches!(
            access.write_text(&"a".repeat(CLIPBOARD_MAX_BYTES + 1)),
            Err(DesktopError::ClipboardLimit { .. })
        ));
    }

    #[test]
    fn window_requests_validate_and_keep_the_first_scoped_handler() {
        use crate::{
            WindowOptions,
            desktop::{SceneWindow, WidgetWindow},
            scene::{NodeSpec, RectPx, Rgba, Scene},
            widgets::{Theme, Widget, WidgetError, Widgets},
        };
        use std::{cell::Cell, rc::Rc};
        let window = |width, title: &str| WidgetWindow {
            view: SceneWindow {
                options: WindowOptions {
                    width,
                    height: 32,
                    title: title.into(),
                },
                scene: Scene::new(RectPx {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                })
                .unwrap(),
                layout: None,
                background: Theme::default().workspace,
            },
            widgets: Widgets::new(Theme::default()).unwrap(),
        };
        let mut access = DesktopAccess {
            capabilities: Capabilities {
                text_clipboard: false,
                file_drop: false,
            },
            clipboard: None,
            dialog: None,
            new_window: None,
            can_request: true,
        };
        assert!(matches!(
            access.open_window(window(0, "invalid"), |_, _, _, _| Ok(())),
            Err(DesktopError::InvalidWindowSize)
        ));
        assert!(access.new_window.is_none());
        let mut dangling = window(40, "missing node");
        let node = dangling
            .view
            .scene
            .insert(NodeSpec {
                parent: None,
                bounds: RectPx {
                    left: 0,
                    top: 0,
                    right: 10,
                    bottom: 10,
                },
                visible: true,
                hit_testable: false,
                focusable: false,
                fill: Rgba {
                    red: 0,
                    green: 0,
                    blue: 0,
                    alpha: 0,
                },
            })
            .unwrap();
        dangling
            .widgets
            .bind(&dangling.view.scene, node, Widget::Separator)
            .unwrap();
        dangling.view.scene.remove(node).unwrap();
        assert!(matches!(
            access.open_window(dangling, |_, _, _, _| Ok(())),
            Err(DesktopError::Widget(WidgetError::UnknownNode { node: missing })) if missing == node
        ));
        assert!(access.new_window.is_none());
        let mut foreign = window(40, "foreign layout leaf");
        foreign.view.layout = Some(
            crate::layout::MeasuredLayout::measure(&crate::layout::LayoutNode::Leaf {
                node,
                preferred: crate::layout::LogicalSize {
                    width: 10,
                    height: 10,
                },
            })
            .unwrap(),
        );
        assert!(matches!(
            access.open_window(foreign, |_, _, _, _| Ok(())),
            Err(DesktopError::Widget(WidgetError::Scene(crate::scene::SceneError::UnknownNode { node: missing }))) if missing == node
        ));
        assert!(access.new_window.is_none());
        let calls = Rc::new(Cell::new(0));
        let handled = Rc::clone(&calls);
        access
            .open_window(window(40, "first"), move |_, _, _, _| {
                handled.set(handled.get() + 1);
                Ok(())
            })
            .unwrap();
        assert!(matches!(
            access.open_window(window(40, "second"), |_, _, _, _| Ok(())),
            Err(DesktopError::WindowPending)
        ));
        let PendingWindow {
            mut window,
            mut handler,
        } = *access.new_window.take().unwrap();
        assert_eq!(window.view.options.title, "first");
        assert_eq!(calls.get(), 0);
        handler(
            DesktopEvent::File(FileEvent::HoverEnded),
            &mut window.view.scene,
            &mut window.widgets,
            &mut access,
        )
        .unwrap();
        assert_eq!(calls.get(), 1);
    }
}
