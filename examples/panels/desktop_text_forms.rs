use super::panel_support::PanelNode;
use pixelui::controls::{ControlChange, ControlId, ControlKind, ControlSpec};
use pixelui::desktop::{DesktopEvent, WidgetWindow, run_desktop_windows};
use pixelui::input::Shortcut;
use pixelui::layout::{LayoutNode, LogicalSize, MeasuredLayout};
use pixelui::scene::{NodeId, RectPx, Rgba, Scene};
use pixelui::text::{Edit, TextError};
use pixelui::widgets::{
    ComboMode, ComboSpec, ComboValue, Icon, IconStyle, List, ListRow, ListRowKind,
    ListSelectionMode, PaletteCommand, Progress, RowKey, SelectListSpec, SelectOption, TextField,
    TextRole, Theme, Widget, WidgetError, WidgetMessage, Widgets,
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
    let compact = root.is_some();
    let clear = ControlId(4001);
    let reset = ControlId(4003);
    let palette = if compact {
        let opener = if cfg!(target_os = "macos") {
            "⌘K"
        } else {
            "Ctrl+K"
        };
        let picker = widgets.mount_command_palette(
            scene,
            root,
            opener.into(),
            Shortcut::new('K', false).unwrap(),
            vec![
                PaletteCommand {
                    id: clear,
                    title: "Clear search".into(),
                    keywords: "erase query blank".into(),
                    shortcut: None,
                    enabled: true,
                },
                PaletteCommand {
                    id: reset,
                    title: "Reset submissions".into(),
                    keywords: "counter zero progress".into(),
                    shortcut: None,
                    enabled: true,
                },
                PaletteCommand {
                    id: ControlId(4004),
                    title: "Publish search".into(),
                    keywords: "share query".into(),
                    shortcut: Shortcut::new('P', true),
                    enabled: false,
                },
            ],
        )?;
        #[cfg(feature = "accessibility")]
        widgets.set_accessible_name(scene, picker.node, "Command palette".into())?;
        widgets.set_text_role(scene, picker.node, TextRole::Hint)?;
        Some(picker)
    } else {
        None
    };
    let intro = if compact {
        let node = scene.panel_node(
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
            node,
            Widget::Label {
                text: "Searchable picks".into(),
            },
        )?;
        widgets.set_text_role(scene, node, TextRole::Hint)?;
        Some((
            LayoutNode::Leaf {
                node,
                preferred: LogicalSize {
                    width: 284,
                    height: 18,
                },
            },
            searchable_pickers(scene, widgets, root)?,
        ))
    } else {
        None
    };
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
    widgets.set_icon(
        scene,
        query,
        Some(IconStyle {
            icon: Icon::named("search").unwrap(),
            side: 14,
            tint: None,
        }),
    )?;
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
                    [20, 32, 44, 27, 27, 20, 32, 26][index]
                } else if index == 2 {
                    66
                } else {
                    31
                },
            },
        })
        .collect::<Vec<_>>();
    let combo = if compact {
        let engines = widgets.mount_combo_box(
            scene,
            root,
            ComboSpec {
                label: "Render engine".into(),
                mode: ComboMode::Strict,
                options: vec![engine(0, "Automatic")],
                value: Some(ComboValue::Choice(RowKey(0))),
            },
        )?;
        let tags = widgets.mount_combo_box(
            scene,
            root,
            ComboSpec {
                label: "Custom tag".into(),
                mode: ComboMode::FreeText,
                options: RECENT
                    .into_iter()
                    .enumerate()
                    .map(|(i, value)| engine(i as u64, value))
                    .collect(),
                value: Some(ComboValue::Text("Draft".into())),
            },
        )?;
        Some([engines, tags])
    } else {
        None
    };
    let combo_fields = combo.map(|fields| {
        fields.map(|mut picker| {
            picker.preferred.width = 139;
            picker.layout()
        })
    });
    let combo_caption = if compact {
        let node = scene.panel_node(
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
        widgets.bind_managed(
            scene,
            node,
            Widget::Label {
                text: "Engine (strict) · Custom tag (free text)".into(),
            },
        )?;
        widgets.set_text_role(scene, node, TextRole::Hint)?;
        Some(LayoutNode::Leaf {
            node,
            preferred: LogicalSize {
                width: 280,
                height: 18,
            },
        })
    } else {
        None
    };
    let (heading, pickers) = match intro {
        Some((heading, pickers)) => (Some(heading), pickers),
        None => (None, searchable_pickers(scene, widgets, root)?),
    };
    let command_header = heading.zip(palette).map(|(heading, picker)| {
        let mut picker = picker;
        picker.preferred = LogicalSize {
            width: 90,
            height: 21,
        };
        let LayoutNode::Leaf { node, .. } = heading else {
            unreachable!()
        };
        [
            LayoutNode::Leaf {
                node,
                preferred: LogicalSize {
                    width: 192,
                    height: 18,
                },
            },
            picker.layout(),
        ]
    });
    let picker_row = LayoutNode::Row {
        children: &pickers,
        gap: 2,
    };
    if let Some(header) = &command_header {
        children.splice(
            ..0,
            [
                LayoutNode::Strip {
                    axis: pixelui::layout::StripAxis::Horizontal,
                    children: header,
                    gap: 2,
                    stretch_child: 0,
                },
                picker_row,
            ],
        );
        if let (Some(caption), Some(fields)) = (combo_caption, &combo_fields) {
            children.splice(
                8..8, // Preserve the search and password positions in short windows.
                [
                    caption,
                    LayoutNode::Row {
                        children: fields,
                        gap: 2,
                    },
                ],
            );
        }
        let symbols = [
            ("👩‍💻", "Technologist", "People", "developer coder laptop"),
            ("❤️", "Red heart", "Emoji", "love favorite"),
            ("🇨🇦", "Flag of Canada", "Flags", "maple country"),
            ("↗", "Up-right arrow", "Arrows", "outbound diagonal"),
            ("→", "Right arrow", "Arrows", "next forward"),
            ("✓", "Check mark", "Marks", "done approved"),
        ]
        .into_iter()
        .enumerate()
        .map(
            |(index, (glyph, name, category, keywords))| pixelui::widgets::SymbolItem {
                key: RowKey(index as u64),
                glyph: glyph.into(),
                name: name.into(),
                category: category.into(),
                keywords: keywords.into(),
            },
        )
        .collect();
        let symbols = widgets.mount_symbol_picker(
            scene,
            root,
            "Insert symbol into search",
            query,
            symbols,
        )?;
        children.insert(10, symbols.layout());
        widgets.bind_shortcut(clear, Shortcut::new('L', false).unwrap())?;
        let recorder = widgets.mount_shortcut_recorder(scene, root, "Clear query", clear)?;
        children.insert(11, recorder.layout());
    } else {
        children.push(picker_row);
    }
    let layout = MeasuredLayout::measure(&LayoutNode::Column {
        children: &children,
        gap: 2,
    })?;
    let mut count = 0;
    Ok((
        layout,
        Box::new(move |event, scene, widgets, _services| {
            match event {
                DesktopEvent::Widget(WidgetMessage::ComboQuery { node, revision })
                    if combo.is_some_and(|[engine, _]| node == engine.node) =>
                {
                    // Substitute a worker response carrying the same node/revision for this in-memory catalog.
                    let query = widgets
                        .text_editor(node)
                        .map_or("", |editor| editor.text())
                        .trim()
                        .to_lowercase();
                    let matches = ["Automatic", "Raster", "Software", "Vector"]
                        .into_iter()
                        .enumerate()
                        .filter(|(_, label)| label.to_lowercase().contains(&query))
                        .map(|(i, label)| engine(i as u64, label))
                        .collect();
                    widgets.replace_combo_options(scene, node, revision, matches)?;
                }
                DesktopEvent::Widget(WidgetMessage::CommandInvoked { node, id })
                    if palette.is_some_and(|palette| palette.node == node) =>
                {
                    if id == clear {
                        replace_query(scene, widgets, query, suggestions, "")?;
                    }
                    if id == reset {
                        count = 0;
                        widgets.set_progress(
                            scene,
                            submissions,
                            Progress {
                                completed: 0,
                                total: 10,
                            },
                        )?;
                    }
                }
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

fn engine(key: u64, label: &str) -> SelectOption {
    SelectOption {
        key: RowKey(key),
        label: label.into(),
    }
}

fn searchable_pickers(
    scene: &mut Scene,
    widgets: &mut Widgets,
    root: Option<NodeId>,
) -> Result<[LayoutNode<'static>; 2], WidgetError> {
    let mut brushes = vec![ListRow::section(RowKey(1000), "Drawing tools")];
    brushes.extend(
        ["Soft pencil", "Ink pen", "墨笔", "Pixel pen"]
            .into_iter()
            .enumerate()
            .map(|(i, label)| ListRow::item(RowKey(i as u64), label)),
    );
    brushes.push(ListRow {
        key: RowKey(1001),
        label: "Watercolor (not installed)".into(),
        kind: ListRowKind::Disabled,
    });
    brushes.push(ListRow::section(RowKey(1002), "Brush library"));
    brushes.extend((1..=80).map(|i| ListRow::item(RowKey(i + 10), format!("Brush {i:02}"))));
    let mut preset = widgets.mount_select_list(
        scene,
        root,
        SelectListSpec {
            label: "Brush preset".into(),
            rows: brushes,
            selected: Vec::new(),
            mode: ListSelectionMode::Single,
            searchable: true,
        },
    )?;
    let mut tags = widgets.mount_select_list(
        scene,
        root,
        SelectListSpec {
            label: "Asset tags".into(),
            selected: Vec::new(),
            mode: ListSelectionMode::Multiple,
            searchable: true,
            rows: vec![
                ListRow::section(RowKey(10), "Materials"),
                ListRow::item(RowKey(0), "Ink"),
                ListRow::item(RowKey(3), "Texture"),
                ListRow::section(RowKey(11), "Subject"),
                ListRow::item(RowKey(1), "Reference"),
                ListRow::item(RowKey(2), "Sky"),
            ],
        },
    )?;
    let pen = IconStyle {
        icon: Icon::named("edit").unwrap(),
        side: 16,
        tint: None,
    };
    widgets.set_icon(scene, preset.node, Some(pen))?;
    for option in [RowKey(0), RowKey(1), RowKey(2), RowKey(3)] {
        widgets.set_item_icon(scene, preset.node, option, Some(pen))?;
    }
    preset.preferred.width = 140;
    tags.preferred.width = 140;
    for node in [preset.node, tags.node] {
        widgets.set_text_role(scene, node, TextRole::Hint)?;
    }
    Ok([preset.layout(), tags.layout()])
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
