use super::panel_support::PanelNode;
use pixelui::controls::{ControlChange, ControlId, ControlKind, ControlSpec};
use pixelui::desktop::{DesktopEvent, WidgetWindow, run_desktop_windows};
use pixelui::layout::{LayoutNode, LogicalSize, MeasuredLayout};
use pixelui::scene::{NodeId, RectPx, Rgba, Scene};
use pixelui::text::{Edit, TextError};
use pixelui::widgets::{
    List, ListSelectionMode, Progress, RowKey, SelectOption, SelectSpec, TextField, TextRole,
    Theme, Widget, WidgetError, WidgetMessage, Widgets,
};

const RECENT: [&str; 3] = ["PixelUI", "Calendar", "中文"];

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
                "PixelUI — Text forms",
                [284, 330],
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
    let clear = ControlId(4001);
    let search_link = ControlId(4002);
    let mut rows = Vec::new();
    for (widget, interactive) in [
        (
            Widget::Label {
                text: if root.is_some() {
                    "Search · Down for options"
                } else {
                    "Search: Down for suggestions"
                }
                .into(),
            },
            false,
        ),
        (
            Widget::TextField(Box::new(TextField::search(256, String::from("中文"))?)),
            true,
        ),
        (
            Widget::List(List::new(22, RECENT.map(str::to_owned).into())?),
            true,
        ),
        (
            Widget::Control {
                id: clear,
                spec: ControlSpec {
                    enabled: true,
                    kind: ControlKind::Button(if root.is_some() {
                        pixelui::controls::ButtonStyle::Secondary
                    } else {
                        pixelui::controls::ButtonStyle::Destructive
                    }),
                },
                label: String::from("Clear query"),
                skin: None,
            },
            true,
        ),
        (
            Widget::Progress {
                label: String::from("Submissions"),
                value: Progress {
                    completed: 0,
                    total: 10,
                },
            },
            false,
        ),
        (
            Widget::Label {
                text: if root.is_some() {
                    "Password (no copy)"
                } else {
                    "Password (copy disabled)"
                }
                .into(),
            },
            false,
        ),
        (
            Widget::TextField(Box::new(TextField::password(128, String::from("demo"))?)),
            true,
        ),
        (
            Widget::Control {
                id: search_link,
                spec: ControlSpec {
                    enabled: true,
                    kind: ControlKind::Link,
                },
                label: String::from("Go to search"),
                skin: None,
            },
            true,
        ),
    ] {
        let node = scene.panel_node(
            root,
            bounds,
            [true, interactive, interactive],
            Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            },
        )?;
        widgets.bind(scene, node, widget)?;
        rows.push(node);
    }
    let query = rows[1];
    let suggestions = rows[2];
    let submissions = rows[4];
    widgets.bind_search_suggestions(scene, query, suggestions)?;
    if root.is_some() {
        for node in [query, suggestions, rows[5], rows[6]] {
            widgets.set_text_role(scene, node, TextRole::Body)?;
        }
        for node in [rows[0], submissions] {
            widgets.set_text_role(scene, node, TextRole::Hint)?;
        }
    }
    // Keep the password beside its note before secondary status and navigation.
    let order = if root.is_some() {
        [0, 1, 2, 3, 5, 6, 4, 7]
    } else {
        [0, 1, 2, 3, 4, 5, 6, 7]
    };
    let mut children = order
        .into_iter()
        .map(|index| LayoutNode::Leaf {
            node: rows[index],
            preferred: LogicalSize {
                width: 284,
                height: if root.is_some() {
                    [20, 32, 66, 27, 27, 20, 32, 26][index]
                } else if index == 2 {
                    66
                } else {
                    31
                },
            },
        })
        .collect::<Vec<_>>();
    let brushes = ["Soft pencil", "Ink pen", "墨笔", "Pixel pen"]
        .into_iter()
        .map(str::to_owned)
        .chain((1..=80).map(|i| format!("Brush {i:02}")))
        .enumerate()
        .map(|(i, label)| SelectOption {
            key: RowKey(i as u64),
            label,
        })
        .collect();
    let mut preset = widgets.mount_select(
        scene,
        root,
        SelectSpec {
            label: "Brush preset".into(),
            options: brushes,
            selected: vec![RowKey(0)],
            mode: ListSelectionMode::Single,
        },
    )?;
    let mut tags = widgets.mount_select(
        scene,
        root,
        SelectSpec {
            label: "Asset tags".into(),
            selected: Vec::new(),
            mode: ListSelectionMode::Multiple,
            options: ["Ink", "Reference", "Sky", "Texture"]
                .into_iter()
                .enumerate()
                .map(|(i, label)| SelectOption {
                    key: RowKey(i as u64),
                    label: label.into(),
                })
                .collect(),
        },
    )?;
    preset.preferred.width = 140;
    tags.preferred.width = 140;
    let pickers = [preset.layout(), tags.layout()];
    children.push(LayoutNode::Row {
        children: &pickers,
        gap: 2,
    });
    let layout = MeasuredLayout::measure(&LayoutNode::Column {
        children: &children,
        gap: 2,
    })?;
    let mut count = 0;
    Ok((
        layout,
        Box::new(move |event, scene, widgets, _services| {
            match event {
                DesktopEvent::Widget(WidgetMessage::TextChanged { node, .. }) if node == query => {
                    let nonempty = widgets
                        .text_editor(query)
                        .is_some_and(|editor| !editor.text().is_empty());
                    scene
                        .set_visible(suggestions, nonempty)
                        .map_err(WidgetError::Scene)?;
                }
                DesktopEvent::Widget(WidgetMessage::ListActivated { node, row })
                    if node == suggestions =>
                {
                    if let Some(value) = RECENT.get(row.0) {
                        replace_query(scene, widgets, query, suggestions, value)?;
                    }
                }
                DesktopEvent::Widget(WidgetMessage::SearchSubmitted { node }) if node == query => {
                    count = (count + 1) % 11;
                    scene
                        .set_visible(suggestions, false)
                        .map_err(WidgetError::Scene)?;
                    widgets.set_progress(
                        scene,
                        submissions,
                        Progress {
                            completed: count,
                            total: 10,
                        },
                    )?;
                }
                DesktopEvent::Widget(WidgetMessage::Control(event))
                    if event.control == clear && event.change == ControlChange::Activated =>
                {
                    replace_query(scene, widgets, query, suggestions, "")?;
                }
                DesktopEvent::Widget(WidgetMessage::Control(event))
                    if event.control == search_link
                        && event.change == ControlChange::LinkRequested =>
                {
                    scene.set_focus(Some(query)).map_err(WidgetError::Scene)?;
                }
                _ => {}
            }
            Ok(())
        }),
    ))
}

fn replace_query(
    scene: &mut Scene,
    widgets: &mut Widgets,
    query: NodeId,
    suggestions: NodeId,
    value: &str,
) -> Result<(), WidgetError> {
    // An accessibility action need not move keyboard focus. Let the native
    // input method finish its transaction rather than overwriting it here.
    match widgets.edit_text(scene, query, Edit::ReplaceAll(value)) {
        Err(WidgetError::Text(TextError::CompositionActive)) => return Ok(()),
        result => {
            result?;
        }
    }
    scene.set_focus(Some(query)).map_err(WidgetError::Scene)?;
    scene
        .set_visible(suggestions, false)
        .map_err(WidgetError::Scene)?;
    Ok(())
}
