//! Ordinary two-window file workflow. Both windows reuse the same chooser ID.

mod ui;
use pixelui::{
    controls::{ControlChange, ControlId},
    desktop::{
        DesktopAccess, DesktopError, DesktopEvent, DialogId, FileChoice, FileDialog, FileEvent,
        WidgetWindow, run_desktop_windows,
    },
    input::Shortcut,
    layout::{LayoutNode, MeasuredLayout},
    scene::{NodeId, Scene},
    text::{Edit, TextMode, TextOptions},
    widgets::{TextField, Theme, Widget, WidgetError, WidgetMessage, Widgets},
};
use std::{error::Error, io, path::PathBuf};
use ui::{button, leaf, slot};

const CHOOSE: DialogId = DialogId(1);
const OPEN: ControlId = ControlId(1);
const SAVE: ControlId = ControlId(2);

#[derive(Clone, Copy)]
enum Kind {
    Open,
    Save,
}
#[derive(Debug, PartialEq, Eq)]
enum Io {
    Read(PathBuf),
    Write(PathBuf, String),
}

pub(crate) struct Document {
    pub(crate) field: NodeId,
    status: NodeId,
    filename: String,
    pending: Option<Kind>,
}

impl Document {
    fn complete(&mut self, id: DialogId, choice: FileChoice, draft: &str) -> Option<Io> {
        if id != CHOOSE {
            return None;
        }
        match (self.pending.take(), choice) {
            (Some(Kind::Open), FileChoice::Selected(path)) => Some(Io::Read(path)),
            (Some(Kind::Save), FileChoice::Selected(path)) => Some(Io::Write(path, draft.into())),
            _ => None,
        }
    }

    fn message(
        &mut self,
        event: DesktopEvent,
        scene: &mut Scene,
        widgets: &mut Widgets,
        access: &mut DesktopAccess<'_>,
    ) -> Result<(), DesktopError> {
        let field = widgets
            .text_editor(self.field)
            .ok_or(WidgetError::NotTextField { node: self.field })?;
        let status = match event {
            DesktopEvent::Widget(WidgetMessage::Control(event))
                if event.change == ControlChange::Activated =>
            {
                if field.is_composing() {
                    return Ok(());
                }
                let (kind, request) = match event.control {
                    OPEN => (
                        Kind::Open,
                        FileDialog::Open {
                            title: "打开笔记".into(),
                        },
                    ),
                    SAVE => (
                        Kind::Save,
                        FileDialog::Save {
                            title: "保存笔记".into(),
                            suggested_name: self.filename.clone(),
                        },
                    ),
                    _ => return Ok(()),
                };
                access.request_file(CHOOSE, request)?;
                self.pending = Some(kind);
                if access.capabilities().text_clipboard {
                    "Choosing path…"
                } else {
                    "Choosing path (clipboard unavailable)…"
                }
                .into()
            }
            DesktopEvent::DialogComplete { id, choice } => {
                match self.complete(id, choice, field.text()) {
                    None => "No file selected".into(),
                    Some(Io::Read(path)) => {
                        // Bounded decoding; file selection itself performed no I/O.
                        use std::io::Read;
                        let mut value = String::new();
                        let read = std::fs::File::open(&path)
                            .and_then(|file| file.take(65_537).read_to_string(&mut value));
                        match read {
                            Ok(_) => {
                                match widgets.edit_text(scene, self.field, Edit::ReplaceAll(&value))
                                {
                                    Ok(_) => "Opened".into(),
                                    Err(error) => format!("Draft unchanged: {error}"),
                                }
                            }
                            Err(error) => friendly_io(error),
                        }
                    }
                    Some(Io::Write(path, value)) => match std::fs::write(path, value) {
                        Ok(()) => "Saved".into(),
                        Err(error) => friendly_io(error),
                    },
                }
            }
            DesktopEvent::File(FileEvent::Dropped(_)) => {
                "Path received; use Open to read a file".into()
            }
            _ => return Ok(()),
        };
        widgets.set_label(scene, self.status, status)?;
        Ok(())
    }
}

fn friendly_io(error: io::Error) -> String {
    format!("File operation failed: {}", error.kind())
}

pub(crate) fn build(
    title: &str,
    filename: &str,
) -> Result<(WidgetWindow, Document), Box<dyn Error>> {
    let mut scene = ui::empty_scene()?;
    let theme = Theme::default();
    let mut widgets = Widgets::new(theme)?;
    let status = slot(&mut scene, None, true, false)?;
    let open = slot(&mut scene, None, true, true)?;
    let save = slot(&mut scene, None, true, true)?;
    let field = slot(&mut scene, None, true, true)?;
    let secret_label = slot(&mut scene, None, true, false)?;
    let secret = slot(&mut scene, None, true, true)?;
    widgets.bind_managed(
        &scene,
        status,
        Widget::Label {
            text: "Ready".into(),
        },
    )?;
    widgets.bind_managed(&scene, open, button(OPEN, "打开"))?;
    widgets.bind_managed(&scene, save, button(SAVE, "保存"))?;
    widgets.bind_managed(
        &scene,
        field,
        Widget::TextField(Box::new(TextField::new(
            TextOptions {
                mode: TextMode::MultiLine,
                ..TextOptions::default()
            },
            String::new(),
        )?)),
    )?;
    widgets.bind_managed(
        &scene,
        secret_label,
        Widget::Label {
            text: "Private scratch field (never saved)".into(),
        },
    )?;
    widgets.bind_managed(
        &scene,
        secret,
        Widget::TextField(Box::new(TextField::password(128, String::new())?)),
    )?;
    widgets.label_field(&mut scene, secret, Some(secret_label))?;
    widgets.set_text_action_guards(&mut scene, field, &[OPEN, SAVE])?;
    widgets.bind_shortcut(OPEN, Shortcut::new('o', false).unwrap())?;
    widgets.bind_shortcut(SAVE, Shortcut::new('s', false).unwrap())?;
    let buttons = [leaf(open, 110, 28), leaf(save, 110, 28)];
    let children = [
        leaf(status, 280, 24),
        LayoutNode::Row {
            children: &buttons,
            gap: 4,
        },
        leaf(secret_label, 280, 20),
        leaf(secret, 280, 26),
        leaf(field, 280, 144),
    ];
    let layout = MeasuredLayout::measure(&LayoutNode::Strip {
        children: &children,
        axis: pixelui::layout::StripAxis::Vertical,
        stretch_child: 4,
        gap: 5,
    })?;
    Ok((
        ui::window(title, theme, scene, widgets, layout),
        Document {
            field,
            status,
            filename: filename.into(),
            pending: None,
        },
    ))
}

/// Both initial documents share this callback; route by the scene passed
/// by the runner, not by focus, window order, or a window-local command ID.
pub(crate) fn shared_handler(
    mut a: Document,
    mut b: Document,
) -> impl FnMut(DesktopEvent, &mut Scene, &mut Widgets, &mut DesktopAccess<'_>) -> Result<(), DesktopError>
{
    move |event, scene, widgets, access| {
        if scene.contains_node(a.field) {
            a.message(event, scene, widgets, access)
        } else if scene.contains_node(b.field) {
            b.message(event, scene, widgets, access)
        } else {
            Ok(())
        }
    }
}

pub(crate) fn main() -> Result<(), Box<dyn Error>> {
    let (first, a) = build("上午笔记", "上午-é.txt")?;
    let (second, b) = build("下午笔记", "下午-é.txt")?;
    run_desktop_windows(vec![first, second], shared_handler(a, b))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancel_never_requests_io_and_two_documents_can_reuse_the_same_id() {
        let (first, mut a) = build("一", "上午-é.txt").unwrap();
        let (second, mut b) = build("二", "下午-é.txt").unwrap();
        first.validate().unwrap();
        second.validate().unwrap();
        assert!(!second.view.scene.contains_node(a.field));
        assert!(!first.view.scene.contains_node(b.field));
        a.pending = Some(Kind::Open);
        b.pending = Some(Kind::Save);
        assert_eq!(a.complete(CHOOSE, FileChoice::NoSelection, "未保存"), None);
        assert_eq!(b.complete(CHOOSE, FileChoice::NoSelection, "下"), None);
        let path = PathBuf::from("挑选的文件/下午-é.txt");
        assert_eq!(
            a.complete(CHOOSE, FileChoice::Selected(path.clone()), "stale"),
            None
        );
        b.pending = Some(Kind::Save);
        assert_eq!(
            b.complete(CHOOSE, FileChoice::Selected(path.clone()), "下午"),
            Some(Io::Write(path, "下午".into()))
        );
        assert!(a.pending.is_none());
    }
}
