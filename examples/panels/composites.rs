//! Shared by the Gallery's Components tab and the standalone example.

use super::panel_support::PanelNode;
use pixelui::{
    controls::{ButtonStyle, ControlChange, ControlId, ControlKind, ControlSpec},
    layout::{LayoutNode, LogicalSize, MeasuredLayout, StripAxis},
    scene::{NodeId, RectPx, Rgba, Scene},
    widgets::{
        CivilMonth, PickerChange, PickerSpec, Theme, Weekday, Widget, WidgetError, WidgetMessage,
        Widgets,
        components::{
            disclosure::{Accordion, AccordionMode, Collapsible, DisclosureSectionSpec},
            display::{
                Avatar, Tone, alert, avatar, avatar_group, badge, description_list, key_badge,
                skeleton,
            },
            floating::{FloatingPanel, FloatingPanelSpec},
            navigation::{
                Breadcrumb, BreadcrumbAction, BreadcrumbItem, Pagination, PaginationAction,
                PaginationMode, StepItem, Steps,
            },
            rich_text::{RichText, TextRun},
            toast::ToastSpec,
        },
    },
};
use std::error::Error;

const EMPTY: RectPx = RectPx {
    left: 0,
    top: 0,
    right: 0,
    bottom: 0,
};
const CLEAR: Rgba = Rgba {
    red: 0,
    green: 0,
    blue: 0,
    alpha: 0,
};
const PATH: ControlId = ControlId(10_001);
pub(super) const SHOW: ControlId = ControlId(10_002);
pub(super) const NOTIFY: ControlId = ControlId(10_003);

type Handler = Box<dyn FnMut(WidgetMessage, &mut Scene, &mut Widgets) -> Result<(), WidgetError>>;

pub(super) fn mount(
    scene: &mut Scene,
    widgets: &mut Widgets,
    root: Option<NodeId>,
) -> Result<(MeasuredLayout, Handler), Box<dyn Error>> {
    let path = Breadcrumb::mount(
        scene,
        widgets,
        root,
        &[BreadcrumbItem {
            control: PATH,
            label: "Workspace",
            width: 96,
            icon: None,
            enabled: true,
        }],
        "Assets",
        110,
    )?;
    let titles = ["Load", "Edit", "Save"];
    let mode = PaginationMode::Numbered { siblings: 1 };
    let mut pagination = Pagination::mount(
        scene,
        widgets,
        root,
        titles.len(),
        0,
        mode,
        &(0..mode.control_count(titles.len()) as u32)
            .map(|i| ControlId(10_010 + i))
            .collect::<Vec<_>>(),
    )?;
    let mut steps = Steps::mount(
        scene,
        widgets,
        root,
        StripAxis::Horizontal,
        &titles.map(|title| StepItem {
            title,
            description: None,
            icon: None,
            width: 89,
        }),
        0,
        &[],
    )?;

    let summary = node(scene, root, false, CLEAR)?;
    RichText::new([
        TextRun::new("Retained ").bold(),
        TextRun::new("controls. "),
        TextRun::new("Tab").code(),
        TextRun::new(" moves focus."),
    ])?
    .bind(widgets, scene, summary)?;
    let owner = avatar(widgets, scene, root, EMPTY, Avatar::new("Ada North"))?;
    let faces = avatar_group(
        widgets,
        scene,
        root,
        EMPTY,
        [
            Avatar::new("Jun Park"),
            Avatar::new("Mia Lee"),
            Avatar::new("Sam Lee"),
        ],
        2,
    )?;
    let pill = badge(widgets, scene, root, EMPTY, "Ready", Tone::Success)?;
    let key = key_badge(widgets, scene, root, EMPTY, "Tab")?;
    let notice = alert(
        widgets,
        scene,
        root,
        EMPTY,
        "Choose a page to update the steps.",
        Tone::Info,
    )?;
    let display = [
        leaf(owner, 32, 30),
        leaf(faces, 88, 30),
        leaf(pill, 62, 26),
        leaf(key, 44, 26),
    ];

    let notes = section(scene, root, 10_020, "Asset details", true)?;
    let details = description_list(
        widgets,
        scene,
        Some(notes.content),
        &[("Owner", "Ada North"), ("Format", "Indexed PNG")],
    )?;
    let detail_rows = details
        .iter()
        .map(|&[term, value]| [leaf(term, 70, 20), leaf(value, 165, 20)])
        .collect::<Vec<_>>();
    let detail_layouts = detail_rows
        .iter()
        .map(|children| LayoutNode::Row { children, gap: 6 })
        .collect::<Vec<_>>();
    let details_layout = disclosure_layout(
        notes.content,
        LayoutNode::Column {
            children: &detail_layouts,
            gap: 0,
        },
    );
    let details_trigger = notes.trigger;
    Collapsible::bind(scene, widgets, notes)?;

    let keyboard = section(scene, root, 10_021, "Keyboard", true)?;
    let loading = section(scene, root, 10_022, "Loading preview", false)?;
    let hint = label(
        scene,
        widgets,
        Some(keyboard.content),
        "Arrow keys move between headers.",
    )?;
    let placeholder = skeleton(widgets, scene, Some(loading.content), EMPTY)?;
    let spinner = node(scene, Some(loading.content), false, CLEAR)?;
    widgets.bind(
        scene,
        spinner,
        Widget::Spinner {
            label: "Loading assets…".into(),
        },
    )?;
    // Layer each body over the same slot: a single-open accordion doesn't
    // need to reserve a separate blank row for each collapsed section.
    let accordion_bodies = [
        leaf(keyboard.content, 0, 0),
        leaf(hint, 320, 24),
        leaf(loading.content, 0, 0),
        leaf(placeholder, 320, 24),
        leaf(spinner, 320, 24),
    ];
    let accordion_headers = [
        leaf(keyboard.trigger, 320, 26),
        leaf(loading.trigger, 320, 26),
    ];
    Accordion::bind(
        scene,
        widgets,
        AccordionMode::Single,
        vec![keyboard, loading],
    )?;

    let range_hint = label(scene, widgets, root, "Range: pick two dates")?;
    let calendar = widgets.mount_picker(
        scene,
        root,
        PickerSpec::CalendarRange {
            value: None,
            initial_month: CivilMonth::new(2026, 6)?,
            min: None,
            max: None,
            disabled_dates: &[],
            disabled_weekdays: &[Weekday::Sunday],
            week_start: Weekday::Monday,
        },
    )?;
    let playground = node(scene, root, false, Theme::default().surface)?;
    let inspector = FloatingPanel::install(
        scene,
        widgets,
        Some(playground),
        FloatingPanelSpec {
            title: "Inspector".into(),
            position: [6, 6],
            size: LogicalSize {
                width: 190,
                height: 76,
            },
            resize_minimum: Some(LogicalSize {
                width: 148,
                height: 64,
            }),
        },
    )?;
    let detail = label(
        scene,
        widgets,
        Some(inspector.body()),
        "Drag title or corner",
    )?;
    inspector.layout_body(
        scene,
        widgets,
        MeasuredLayout::measure(&leaf(detail, 148, 30))?,
    )?;
    let show = button(scene, widgets, root, SHOW, "Hide inspector")?;
    let notify = button(scene, widgets, root, NOTIFY, "Show toast")?;
    let actions = [leaf(show, 126, 28), leaf(notify, 98, 28)];
    let utilities = [
        LayoutNode::Row {
            children: &actions,
            gap: 6,
        },
        leaf(playground, 248, 106),
        leaf(range_hint, 248, 24),
        calendar.layout(),
    ];
    let layout = path.with_layout(|path_layout| {
        pagination.with_layout(|pagination_layout| {
            steps.with_layout(|steps_layout| {
                let samples = [
                    path_layout,
                    leaf(summary, 320, 28),
                    LayoutNode::Row {
                        children: &display,
                        gap: 6,
                    },
                    leaf(notice, 320, 28),
                    pagination_layout,
                    steps_layout,
                    leaf(details_trigger, 320, 26),
                    LayoutNode::Layer {
                        children: &details_layout,
                    },
                    LayoutNode::Column {
                        children: &accordion_headers,
                        gap: 4,
                    },
                    LayoutNode::Layer {
                        children: &accordion_bodies,
                    },
                ];
                let columns = [
                    LayoutNode::Column {
                        children: &samples,
                        gap: 5,
                    },
                    LayoutNode::Column {
                        children: &utilities,
                        gap: 5,
                    },
                ];
                MeasuredLayout::measure(&LayoutNode::Flow {
                    children: &columns,
                    column_gap: 12,
                    row_gap: 10,
                })
            })
        })
    })?;

    let mut at_workspace = false;
    let mut inspector_visible = true;
    let handler: Handler = Box::new(move |message, scene, widgets| {
        if let WidgetMessage::PickerChanged {
            node,
            change: PickerChange::CalendarRange(span),
        } = message
            && node == calendar.node
        {
            widgets.set_label(
                scene,
                range_hint,
                format!(
                    "Range: {} / {} to {} / {}",
                    span.start.month().month(),
                    span.start.day(),
                    span.end.month().month(),
                    span.end.day()
                ),
            )?;
        }
        let WidgetMessage::Control(event) = message else {
            return Ok(());
        };
        if let Some(PaginationAction::SelectPage(page)) = pagination.action(event) {
            pagination.set_current(scene, widgets, page)?;
            steps.set_progress(scene, widgets, page, &[])?;
        }
        if let Some(BreadcrumbAction::Navigate(PATH)) = path.action(event) {
            at_workspace = !at_workspace;
            widgets.set_label(
                scene,
                path.current_node(),
                if at_workspace { "Overview" } else { "Assets" }.into(),
            )?;
        }
        if event.control == SHOW && event.change == ControlChange::Activated {
            inspector_visible = !inspector_visible;
            scene.set_visible(inspector.root(), inspector_visible)?;
            widgets.set_label(
                scene,
                show,
                if inspector_visible {
                    "Hide inspector"
                } else {
                    "Show inspector"
                }
                .into(),
            )?;
        }
        if event.control == NOTIFY && event.change == ControlChange::Activated {
            widgets.show_toast(
                scene,
                ToastSpec::new("Preview ready").description("Hover to pause dismissal."),
            )?;
        }
        Ok(())
    });
    Ok((layout, handler))
}

fn node(
    scene: &mut Scene,
    parent: Option<NodeId>,
    interactive: bool,
    fill: Rgba,
) -> Result<NodeId, WidgetError> {
    Ok(scene.panel_node(parent, EMPTY, [true, interactive, interactive], fill)?)
}

fn label(
    scene: &mut Scene,
    widgets: &mut Widgets,
    parent: Option<NodeId>,
    text: &str,
) -> Result<NodeId, WidgetError> {
    let id = node(scene, parent, false, CLEAR)?;
    widgets.bind(scene, id, Widget::Label { text: text.into() })?;
    Ok(id)
}

fn button(
    scene: &mut Scene,
    widgets: &mut Widgets,
    parent: Option<NodeId>,
    id: ControlId,
    label: &str,
) -> Result<NodeId, WidgetError> {
    let node = node(scene, parent, true, CLEAR)?;
    widgets.bind_managed(
        scene,
        node,
        Widget::Control {
            id,
            label: label.into(),
            skin: None,
            spec: ControlSpec {
                kind: ControlKind::Button(ButtonStyle::Secondary),
                enabled: true,
            },
        },
    )?;
    Ok(node)
}

fn section(
    scene: &mut Scene,
    parent: Option<NodeId>,
    id: u32,
    text: &str,
    expanded: bool,
) -> Result<DisclosureSectionSpec, WidgetError> {
    Ok(DisclosureSectionSpec {
        id: ControlId(id),
        trigger: node(scene, parent, true, CLEAR)?,
        content: node(scene, parent, false, CLEAR)?,
        label: text.into(),
        expanded,
    })
}

fn disclosure_layout(content: NodeId, layout: LayoutNode<'_>) -> [LayoutNode<'_>; 2] {
    [leaf(content, 0, 0), layout]
}

fn leaf(node: NodeId, width: u32, height: u32) -> LayoutNode<'static> {
    LayoutNode::Leaf {
        node,
        preferred: LogicalSize { width, height },
    }
}
