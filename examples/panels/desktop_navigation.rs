use super::panel_support::PanelNode;
use pixelui::controls::{
    ButtonStyle, ControlChange, ControlId, ControlKind, ControlSpec, RadioGroup,
};
use pixelui::desktop::{WidgetWindow, run_interactive_windows};
use pixelui::layout::{LayoutNode, LogicalSize, MeasuredLayout, StripAxis};
use pixelui::scene::{NodeId, RectPx, Rgba, Scene};
use pixelui::widgets::{
    GroupKind, List, ListRow, ListRowKind, ListSelectionMode, PageAction, PageDeck, PageId,
    PageMode, PageSpec, RowKey, TextRole, Theme, Widget, WidgetError, WidgetMessage, Widgets,
};

const WORK: PageId = PageId(1);
const SETTINGS: PageId = PageId(2);
const HOME: PageId = PageId(3);
const DETAILS: PageId = PageId(4);
const WORK_TAB: ControlId = ControlId(5001);
const SETTINGS_TAB: ControlId = ControlId(5002);
const OPEN: ControlId = ControlId(5003);
const BACK: ControlId = ControlId(5004);
const DISCLOSE: ControlId = ControlId(5005);
const MOVE_LAST: ControlId = ControlId(5008);

pub fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (window, handler) = build()?;
    run_interactive_windows(vec![window], handler)?;
    Ok(())
}

type DemoHandler = Box<
    dyn FnMut(
        pixelui::widgets::WidgetMessage,
        &mut Scene,
        &mut Widgets,
    ) -> Result<(), pixelui::widgets::WidgetError>,
>;

pub fn build() -> Result<(WidgetWindow, DemoHandler), Box<dyn std::error::Error>> {
    let theme = Theme::default();
    let (mut scene, mut widgets) = super::panel_support::setup(theme)?;
    let (layout, handler) = mount(&mut scene, &mut widgets, None)?;
    Ok((
        WidgetWindow {
            view: super::panel_support::view(
                "PixelUI — Navigation",
                [300, 224],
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
    let mut item = |parent: Option<NodeId>, widget| -> Result<NodeId, Box<dyn std::error::Error>> {
        let interactive = matches!(widget, Widget::Control { .. } | Widget::List(_));
        let node = scene.panel_node(
            parent.or(root),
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
        Ok(node)
    };
    let bar = item(None, group("Navigation", GroupKind::TabStrip))?;
    let group_id = RadioGroup(5001);
    let work_tab = item(
        Some(bar),
        control(
            WORK_TAB,
            "Workspace",
            ControlKind::Tab {
                group: group_id,
                selected: true,
            },
        ),
    )?;
    let settings_tab = item(
        Some(bar),
        control(
            SETTINGS_TAB,
            "Settings",
            ControlKind::Tab {
                group: group_id,
                selected: false,
            },
        ),
    )?;
    let work = item(None, group("Workspace", GroupKind::TabPage))?;
    let settings = item(None, group("Settings", GroupKind::TabPage))?;

    let home = item(Some(work), group("", GroupKind::Section))?;
    let details = item(Some(work), group("", GroupKind::Section))?;
    let summary = item(
        Some(home),
        Widget::Label {
            text: if compact {
                "Browse session files"
            } else {
                "Select a workspace route"
            }
            .into(),
        },
    )?;
    let document = item(
        Some(details),
        Widget::Label {
            text: "2048 files · 0 selected".into(),
        },
    )?;
    let mut rows = vec![ListRow {
        key: RowKey(0),
        label: "Session files".into(),
        kind: ListRowKind::Section,
    }];
    for n in 1..=2048 {
        if n == 1025 {
            rows.push(ListRow {
                key: RowKey(3000),
                label: "Archived".into(),
                kind: ListRowKind::Section,
            });
        }
        rows.push(ListRow {
            key: RowKey(n),
            label: format!("FILE {n:04}"),
            kind: ListRowKind::Item,
        });
    }
    let files = item(
        Some(details),
        Widget::List(
            List::from_rows(19, rows)?
                .with_selection_mode(ListSelectionMode::Multiple)
                .with_reordering()?,
        ),
    )?;
    let open = item(
        Some(home),
        control(
            OPEN,
            "Open details",
            ControlKind::Button(ButtonStyle::Primary),
        ),
    )?;
    let back = item(
        Some(details),
        control(BACK, "Back", ControlKind::Button(ButtonStyle::Secondary)),
    )?;
    let move_last = item(
        Some(details),
        control(
            MOVE_LAST,
            "Move to end",
            ControlKind::Button(ButtonStyle::Secondary),
        ),
    )?;
    let form = item(Some(settings), group("", GroupKind::Form))?;
    let disclose = item(
        Some(form),
        control(
            DISCLOSE,
            if compact {
                "Advanced settings"
            } else {
                "Show advanced settings"
            },
            ControlKind::Disclosure { expanded: true },
        ),
    )?;
    let advanced = item(Some(form), group("", GroupKind::Section))?;
    let snap = item(
        Some(advanced),
        control(
            ControlId(5006),
            if compact {
                "Snap to grid"
            } else {
                "Snap to pixel grid"
            },
            ControlKind::Check { checked: true },
        ),
    )?;
    let hints = item(
        Some(advanced),
        control(
            ControlId(5007),
            "Show hints",
            ControlKind::Check { checked: true },
        ),
    )?;

    if compact {
        for node in [work_tab, settings_tab, document] {
            widgets.set_text_role(scene, node, TextRole::Hint)?;
        }
        for node in [summary, disclose, files, snap, hints] {
            widgets.set_text_role(scene, node, TextRole::Body)?;
        }
    }
    let tab_height = if compact { 25 } else { 30 };
    let bar_items = [
        leaf(work_tab, 140, tab_height),
        leaf(settings_tab, 140, tab_height),
    ];
    let bar_layers = [
        leaf(bar, 282, tab_height),
        LayoutNode::Row {
            children: &bar_items,
            gap: 2,
        },
    ];
    let home_actions = [leaf(open, 150, 32), LayoutNode::Layer { children: &[] }];
    let home_rows = [
        leaf(summary, 282, 33),
        if compact {
            LayoutNode::Strip {
                axis: StripAxis::Horizontal,
                children: &home_actions,
                gap: 0,
                stretch_child: 1,
            }
        } else {
            leaf(open, 282, 34)
        },
        LayoutNode::Layer { children: &[] },
    ];
    let detail_actions = [leaf(back, 120, 30), leaf(move_last, 160, 30)];
    let detail_rows = [
        leaf(document, 282, 26),
        leaf(files, 282, 108),
        LayoutNode::Row {
            children: &detail_actions,
            gap: 2,
        },
    ];
    let home_layers = [
        leaf(home, 282, 95),
        if root.is_some() {
            LayoutNode::Strip {
                axis: StripAxis::Vertical,
                stretch_child: 2,
                children: &home_rows,
                gap: 3,
            }
        } else {
            LayoutNode::Column {
                children: &home_rows[..2],
                gap: 3,
            }
        },
    ];
    let detail_layers = [
        leaf(details, 282, 95),
        LayoutNode::Strip {
            axis: StripAxis::Vertical,
            stretch_child: 1,
            children: &detail_rows,
            gap: 3,
        },
    ];
    let stack_layers = [
        leaf(work, 282, 95),
        LayoutNode::Layer {
            children: &home_layers,
        },
        LayoutNode::Layer {
            children: &detail_layers,
        },
    ];
    let advanced_items = [leaf(snap, 130, 30), leaf(hints, 112, 30)];
    let advanced_layers = [
        leaf(advanced, 282, 60),
        LayoutNode::Flow {
            children: &advanced_items,
            column_gap: 3,
            row_gap: 3,
        },
    ];
    let form_rows = [
        leaf(disclose, 282, 32),
        LayoutNode::Layer {
            children: &advanced_layers,
        },
        LayoutNode::Layer { children: &[] },
    ];
    let settings_layers = [
        leaf(settings, 282, 95),
        leaf(form, 282, 95),
        if root.is_some() {
            LayoutNode::Strip {
                axis: StripAxis::Vertical,
                stretch_child: 2,
                children: &form_rows,
                gap: 3,
            }
        } else {
            LayoutNode::Column {
                children: &form_rows[..2],
                gap: 3,
            }
        },
    ];
    let body = [
        LayoutNode::Layer {
            children: &stack_layers,
        },
        LayoutNode::Layer {
            children: &settings_layers,
        },
    ];
    let rows = [
        LayoutNode::Layer {
            children: &bar_layers,
        },
        LayoutNode::Layer { children: &body },
    ];
    let layout = MeasuredLayout::measure(&if root.is_some() {
        LayoutNode::Strip {
            axis: StripAxis::Vertical,
            stretch_child: 1,
            children: &rows,
            gap: 3,
        }
    } else {
        LayoutNode::Column {
            children: &rows,
            gap: 3,
        }
    })?;
    let mut tabs = PageDeck::new(
        scene,
        PageMode::Tabs,
        &[
            PageSpec {
                id: WORK,
                root: work,
            },
            PageSpec {
                id: SETTINGS,
                root: settings,
            },
        ],
        WORK,
    )?;
    let mut stack = PageDeck::new(
        scene,
        PageMode::Stack,
        &[
            PageSpec {
                id: HOME,
                root: home,
            },
            PageSpec {
                id: DETAILS,
                root: details,
            },
        ],
        HOME,
    )?;
    Ok((
        layout,
        Box::new(move |event, scene, widgets| {
            if let WidgetMessage::Control(event) = event {
                match (event.control, event.change) {
                    (WORK_TAB, ControlChange::Selected { .. }) => {
                        tabs.apply(scene, PageAction::Select(WORK))?;
                    }
                    (SETTINGS_TAB, ControlChange::Selected { .. }) => {
                        tabs.apply(scene, PageAction::Select(SETTINGS))?;
                    }
                    (OPEN, ControlChange::Activated) => {
                        stack.apply(scene, PageAction::Push(DETAILS))?;
                    }
                    (BACK, ControlChange::Activated) => {
                        stack.apply(scene, PageAction::Back)?;
                    }
                    (MOVE_LAST, ControlChange::Activated) => {
                        if let Some(row) = widgets
                            .list_selection(files)
                            .and_then(|rows| rows.first().copied())
                            && let Some(key) = widgets.list_row_key(files, row)
                            && widgets.move_list_row(scene, files, key, None)?.is_some()
                        {
                            widgets.set_label(
                                scene,
                                document,
                                format!("Moved FILE {:04} to end", key.0),
                            )?;
                        }
                    }
                    (DISCLOSE, ControlChange::Expanded(visible)) => scene
                        .set_visible(advanced, visible)
                        .map_err(WidgetError::Scene)?,
                    _ => {}
                }
            }
            if matches!(event, WidgetMessage::ListSelectionChanged { node, .. } if node == files) {
                let count = widgets.list_selection(files).map_or(0, |rows| rows.len());
                widgets.set_label(scene, document, format!("2048 files · {count} selected"))?;
            }
            if let WidgetMessage::ListReordered { node, row, .. } = event
                && node == files
            {
                widgets.set_label(scene, document, format!("Moved FILE {:04}", row.0))?;
            }
            Ok(())
        }),
    ))
}

fn leaf(node: NodeId, width: u32, height: u32) -> LayoutNode<'static> {
    LayoutNode::Leaf {
        node,
        preferred: LogicalSize { width, height },
    }
}

fn group(label: &str, kind: GroupKind) -> Widget {
    Widget::Group {
        label: label.into(),
        kind,
    }
}

fn control(id: ControlId, label: &str, kind: ControlKind) -> Widget {
    Widget::Control {
        id,
        label: label.into(),
        spec: ControlSpec {
            kind,
            enabled: true,
        },
        skin: None,
    }
}
