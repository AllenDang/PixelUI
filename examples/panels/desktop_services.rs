use super::panel_support::PanelNode;
use pixelui::controls::{ControlChange, ControlId, ControlKind, ControlSpec};
use pixelui::desktop::{
    DesktopEvent, DialogId, FileChoice, FileDialog, FileDialogMode, FileEvent, FileFilter,
    ScreenColorChoice, WidgetWindow, run_desktop_windows,
};
use pixelui::layout::{LayoutNode, LogicalSize, MeasuredLayout};
use pixelui::scene::{NodeId, RectPx, Rgba, Scene};
use pixelui::text::{ClipboardAction, Edit, Selection, TextEditor, TextOptions};
use pixelui::widgets::{
    LabelFormat, LabelLayout, LabelOverflow, TextRole, Theme, Widget, WidgetMessage, Widgets,
};

pub fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (window, handler) = build()?;
    run_desktop_windows(vec![window], handler)?;
    Ok(())
}

type DemoHandler = Box<
    dyn FnMut(
        pixelui::desktop::DesktopEvent,
        &mut Scene,
        &mut Widgets,
        &mut pixelui::desktop::DesktopAccess<'_>,
    ) -> Result<(), pixelui::desktop::DesktopError>,
>;

pub fn build() -> Result<(WidgetWindow, DemoHandler), Box<dyn std::error::Error>> {
    let theme = Theme::default();
    let (mut scene, mut widgets) = super::panel_support::setup(theme)?;
    let (layout, handler) = mount(&mut scene, &mut widgets, None)?;
    Ok((
        WidgetWindow {
            view: super::panel_support::view(
                "pixelui — Desktop services",
                [390, 220],
                scene,
                layout,
                theme.workspace,
            ),
            widgets,
        },
        handler,
    ))
}

pub fn mount(
    scene: &mut Scene,
    widgets: &mut Widgets,
    root: Option<NodeId>,
) -> Result<(MeasuredLayout, DemoHandler), Box<dyn std::error::Error>> {
    let bounds = RectPx {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let compact = root.is_some();
    let mut buttons = Vec::new();
    for (id, label) in [
        (1, "Open…"),
        (2, "Save as…"),
        (5, "Open images…"),
        (6, "Export folder…"),
        (3, "Copy 前橋後"),
        (4, "Paste text"),
        (7, "Sample screen"),
    ] {
        let node = scene.panel_node(
            root,
            bounds,
            [true, true, true],
            Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            },
        )?;
        widgets.bind(
            scene,
            node,
            Widget::Control {
                id: ControlId(9000 + id),
                spec: ControlSpec {
                    enabled: true,
                    kind: ControlKind::Button(if compact && id == 1 {
                        pixelui::controls::ButtonStyle::Primary
                    } else {
                        pixelui::controls::ButtonStyle::Secondary
                    }),
                },
                label: label.into(),
                skin: None,
            },
        )?;
        if compact && id >= 3 {
            widgets.set_text_role(scene, node, TextRole::Body)?;
        }
        buttons.push(LayoutNode::Leaf {
            node,
            preferred: LogicalSize {
                width: 120,
                height: if compact { 32 } else { 53 },
            },
        });
    }
    let status = scene.panel_node(
        root,
        bounds,
        [true, false, false],
        Rgba {
            red: 0,
            green: 0,
            blue: 0,
            alpha: 0,
        },
    )?;
    widgets.bind(
        scene,
        status,
        Widget::Label {
            text: if compact {
                "Drop a file into the window"
            } else {
                "Drop a file or choose an action"
            }
            .into(),
        },
    )?;
    if compact {
        widgets.set_text_role(scene, status, TextRole::Body)?;
        widgets.format_label(
            scene,
            status,
            LabelFormat {
                layout: LabelLayout {
                    overflow: LabelOverflow::Wrap,
                    ..LabelLayout::default()
                },
                icon: None,
            },
        )?;
    }
    let layout = MeasuredLayout::measure(&LayoutNode::Column {
        gap: 6,
        children: &[
            LayoutNode::Grid {
                children: &buttons,
                columns: 2,
                gap: 6,
            },
            LayoutNode::Leaf {
                node: status,
                preferred: LogicalSize {
                    width: 240,
                    height: if compact { 46 } else { 26 },
                },
            },
        ],
    })?;
    let mut source = TextEditor::new(TextOptions::default(), "前橋後".into())?;
    source.apply(Edit::Select(Selection {
        anchor: 0,
        caret: source.text().len(),
    }))?;
    let mut target = TextEditor::new(TextOptions::default(), String::new())?;
    let mut export_folder = None;
    Ok((
        layout,
        Box::new(move |event, scene, widgets, desktop| {
            match event {
                DesktopEvent::Widget(WidgetMessage::Control(event))
                    if event.change == ControlChange::Activated =>
                {
                    match event.control {
                        ControlId(9001) => desktop.request_file(
                            DialogId(1),
                            FileDialog::Open {
                                title: "Open Unicode file".into(),
                            },
                        )?,
                        ControlId(9002) => desktop.request_file(
                            DialogId(2),
                            FileDialog::Save {
                                title: "Choose save path".into(),
                                suggested_name: "前橋後.txt".into(),
                            },
                        )?,
                        ControlId(id @ (9005 | 9006)) => {
                            if !desktop.capabilities().file_dialog_options {
                                widgets.set_label(
                                    scene,
                                    status,
                                    "Batch/folder chooser unavailable in this shell".into(),
                                )?;
                            } else {
                                let batch = id == 9005;
                                desktop.request_file(
                                    DialogId(id - 9000),
                                    FileDialog::Options {
                                        title: if batch {
                                            "Choose image files"
                                        } else {
                                            "Choose export folder"
                                        }
                                        .into(),
                                        mode: if batch {
                                            FileDialogMode::OpenMultiple
                                        } else {
                                            FileDialogMode::Folder
                                        },
                                        initial_directory: export_folder.clone(),
                                        filters: if batch {
                                            vec![FileFilter {
                                                name: "Images".into(),
                                                extensions: vec![
                                                    "png".into(),
                                                    "jpg".into(),
                                                    "webp".into(),
                                                ],
                                            }]
                                        } else {
                                            vec![]
                                        },
                                    },
                                )?;
                            }
                        }
                        ControlId(9003) => {
                            let result = source.clipboard(ClipboardAction::Copy, desktop);
                            println!("copy: {result:?}");
                            let label = if matches!(result, Ok(true)) {
                                "Copied 前橋後"
                            } else {
                                "Clipboard unavailable"
                            };
                            widgets.set_label(scene, status, label.into())?;
                        }
                        ControlId(9004) => {
                            let result = target.clipboard(ClipboardAction::Paste, desktop);
                            println!("paste: {result:?}");
                            let label = if matches!(result, Ok(true)) {
                                format!("Pasted: {}", short_label(target.text()))
                            } else {
                                "No text pasted".into()
                            };
                            widgets.set_label(scene, status, label)?;
                        }
                        ControlId(9007) => {
                            if desktop.screen_color_available() {
                                match desktop.request_screen_color(DialogId(7)) {
                                    Ok(()) => widgets.set_label(
                                        scene,
                                        status,
                                        "Click a screen color · Esc cancels".into(),
                                    )?,
                                    Err(pixelui::desktop::DesktopError::DialogPending) => widgets
                                        .set_label(
                                        scene,
                                        status,
                                        "Finish the active native request first".into(),
                                    )?,
                                    Err(error) => return Err(error),
                                }
                            } else {
                                widgets.set_label(
                                    scene,
                                    status,
                                    "Screen sampling unavailable in this shell".into(),
                                )?;
                            }
                        }
                        _ => {}
                    }
                }
                DesktopEvent::File(FileEvent::Dropped(path)) => {
                    println!("drop: {:?}", path.file_name());
                    widgets.set_label(
                        scene,
                        status,
                        format!(
                            "Dropped: {}",
                            short_label(
                                &path
                                    .file_name()
                                    .unwrap_or(path.as_os_str())
                                    .to_string_lossy()
                            )
                        ),
                    )?;
                }
                DesktopEvent::DialogComplete {
                    id,
                    choice: FileChoice::Selected(path),
                } => {
                    println!("{id:?} selected {:?}", path.file_name());
                    widgets.set_label(
                        scene,
                        status,
                        format!(
                            "Selected: {}",
                            short_label(
                                &path
                                    .file_name()
                                    .unwrap_or(path.as_os_str())
                                    .to_string_lossy()
                            )
                        ),
                    )?;
                }
                DesktopEvent::DialogComplete {
                    id: DialogId(5),
                    choice: FileChoice::SelectedFiles(paths),
                } => {
                    widgets.set_label(
                        scene,
                        status,
                        format!("Selected {} image files", paths.len()),
                    )?;
                }
                DesktopEvent::DialogComplete {
                    id: DialogId(6),
                    choice: FileChoice::SelectedFolder(path),
                } => {
                    let name = short_label(
                        &path
                            .file_name()
                            .unwrap_or(path.as_os_str())
                            .to_string_lossy(),
                    );
                    export_folder = Some(path);
                    widgets.set_label(scene, status, format!("Export folder: {name}"))?;
                }
                DesktopEvent::DialogComplete {
                    id,
                    choice: FileChoice::NoSelection,
                } => {
                    println!("{id:?}: no selection");
                    widgets.set_label(scene, status, "No selection".into())?;
                }
                DesktopEvent::ScreenColorComplete {
                    id: DialogId(7),
                    choice,
                } => {
                    let text = match choice {
                        ScreenColorChoice::Picked(Rgba {
                            red, green, blue, ..
                        }) => format!("Screen color: #{red:02X}{green:02X}{blue:02X}"),
                        ScreenColorChoice::NoSelection => "No screen color selected".into(),
                    };
                    widgets.set_label(scene, status, text)?;
                }
                _ => {}
            }
            Ok(())
        }),
    ))
}

fn short_label(text: &str) -> String {
    text.chars()
        .take(52)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}
