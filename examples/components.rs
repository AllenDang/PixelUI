//! Retained navigation, feedback and disclosure controls.

use pixelui::{
    WindowOptions,
    controls::{ButtonStyle, ControlChange, ControlId, ControlKind, ControlSpec},
    desktop::{SceneWindow, WidgetWindow, run_interactive_windows},
    layout::{LayoutNode, LogicalSize, MeasuredLayout, StripAxis},
    scene::{NodeId, NodeSpec, RectPx, Rgba, Scene},
    widgets::{
        CivilMonth, PickerChange, PickerSpec, Theme, Weekday, Widget, WidgetError, WidgetMessage,
        Widgets,
        components::{
            disclosure::{Accordion, AccordionMode, DisclosureSectionSpec},
            display::{Avatar, Tone, alert, avatar_group, badge, key_badge, skeleton},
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
const PATH: ControlId = ControlId(1);
const SHOW: ControlId = ControlId(2);
const NOTIFY: ControlId = ControlId(3);

fn node(
    scene: &mut Scene,
    parent: Option<NodeId>,
    interactive: bool,
) -> Result<NodeId, WidgetError> {
    Ok(scene.insert(NodeSpec {
        parent,
        bounds: EMPTY,
        visible: true,
        hit_testable: interactive,
        focusable: interactive,
        fill: CLEAR,
    })?)
}

fn label(
    scene: &mut Scene,
    widgets: &mut Widgets,
    parent: Option<NodeId>,
    text: &str,
) -> Result<NodeId, WidgetError> {
    let id = node(scene, parent, false)?;
    widgets.bind(scene, id, Widget::Label { text: text.into() })?;
    Ok(id)
}

fn leaf(node: NodeId, width: u32, height: u32) -> LayoutNode<'static> {
    LayoutNode::Leaf {
        node,
        preferred: LogicalSize { width, height },
    }
}

type Handler = Box<dyn FnMut(WidgetMessage, &mut Scene, &mut Widgets) -> Result<(), WidgetError>>;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (window, handler) = build()?;
    run_interactive_windows(vec![window], handler)?;
    Ok(())
}

fn build() -> Result<(WidgetWindow, Handler), Box<dyn std::error::Error>> {
    let options = WindowOptions {
        title: "PixelUI composites".into(),
        width: 650,
        height: 420,
    };
    let theme = Theme::default();
    let mut scene = Scene::new(RectPx {
        right: options.width as i32,
        bottom: options.height as i32,
        ..EMPTY
    })?;
    let mut widgets = Widgets::new(theme)?;

    let path = Breadcrumb::mount(
        &mut scene,
        &mut widgets,
        None,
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
    let mode = PaginationMode::Numbered { siblings: 1 };
    let mut pagination = Pagination::mount(
        &mut scene,
        &mut widgets,
        None,
        4,
        0,
        mode,
        &(0..mode.control_count(4) as u32)
            .map(|i| ControlId(10 + i))
            .collect::<Vec<_>>(),
    )?;
    let mut steps = Steps::mount(
        &mut scene,
        &mut widgets,
        None,
        StripAxis::Horizontal,
        &[
            StepItem {
                title: "Import",
                description: None,
                icon: None,
                width: 83,
            },
            StepItem {
                title: "Review",
                description: None,
                icon: None,
                width: 83,
            },
            StepItem {
                title: "Export",
                description: None,
                icon: None,
                width: 83,
            },
        ],
        0,
        &[],
    )?;

    let summary = node(&mut scene, None, false)?;
    RichText::new([
        TextRun::new("Retained ").bold(),
        TextRun::new("pixels and controls. "),
        TextRun::new("Tab").code(),
        TextRun::new(" moves keyboard focus."),
    ])?
    .bind(&mut widgets, &mut scene, summary)?;
    let faces = avatar_group(
        &mut widgets,
        &mut scene,
        None,
        EMPTY,
        [
            Avatar::new("Ada North"),
            Avatar::new("Jun Park"),
            Avatar::new("Mia Lee"),
        ],
        2,
    )?;
    let pill = badge(
        &mut widgets,
        &mut scene,
        None,
        EMPTY,
        "Ready",
        Tone::Success,
    )?;
    let key = key_badge(&mut widgets, &mut scene, None, EMPTY, "Tab")?;
    let notice = alert(
        &mut widgets,
        &mut scene,
        None,
        EMPTY,
        "Choose a page to update the steps.",
        Tone::Info,
    )?;
    let range_hint = label(&mut scene, &mut widgets, None, "Choose two dates")?;
    let calendar = widgets.mount_picker(
        &mut scene,
        None,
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

    let heads = [node(&mut scene, None, true)?, node(&mut scene, None, true)?];
    let bodies = [
        node(&mut scene, None, false)?,
        node(&mut scene, None, false)?,
    ];
    let hint = label(
        &mut scene,
        &mut widgets,
        Some(bodies[0]),
        "Arrow keys move between headers.",
    )?;
    let placeholder = skeleton(&mut widgets, &mut scene, Some(bodies[1]), EMPTY)?;
    Accordion::bind(
        &mut scene,
        &mut widgets,
        AccordionMode::Single,
        ["Keyboard", "Loading preview"]
            .into_iter()
            .enumerate()
            .map(|(i, name)| DisclosureSectionSpec {
                id: ControlId(20 + i as u32),
                trigger: heads[i],
                content: bodies[i],
                label: name.into(),
                expanded: i == 0,
            })
            .collect(),
    )?;

    let show = node(&mut scene, None, true)?;
    widgets.bind_managed(
        &scene,
        show,
        Widget::Control {
            id: SHOW,
            label: "Hide inspector".into(),
            skin: None,
            spec: ControlSpec {
                kind: ControlKind::Button(ButtonStyle::Primary),
                enabled: true,
            },
        },
    )?;
    let notify = node(&mut scene, None, true)?;
    widgets.bind_managed(
        &scene,
        notify,
        Widget::Control {
            id: NOTIFY,
            label: "Show toast".into(),
            skin: None,
            spec: ControlSpec {
                kind: ControlKind::Button(ButtonStyle::Secondary),
                enabled: true,
            },
        },
    )?;

    let display_row = [leaf(faces, 88, 30), leaf(pill, 62, 25), leaf(key, 44, 25)];
    let body_first = [leaf(bodies[0], 320, 24), leaf(hint, 320, 24)];
    let body_second = [leaf(bodies[1], 320, 24), leaf(placeholder, 320, 24)];
    let actions = [leaf(show, 164, 28), leaf(notify, 130, 28)];
    let layout = path.with_layout(|path_layout| {
        pagination.with_layout(|pagination_layout| {
            steps.with_layout(|steps_layout| {
                let rows = [
                    path_layout,
                    leaf(summary, 365, 30),
                    LayoutNode::Row {
                        children: &display_row,
                        gap: 6,
                    },
                    pagination_layout,
                    steps_layout,
                    leaf(notice, 365, 28),
                    leaf(heads[0], 240, 26),
                    LayoutNode::Layer {
                        children: &body_first,
                    },
                    leaf(heads[1], 240, 26),
                    LayoutNode::Layer {
                        children: &body_second,
                    },
                    LayoutNode::Row {
                        children: &actions,
                        gap: 6,
                    },
                ];
                let calendar_rows = [leaf(range_hint, 230, 28), calendar.layout()];
                let columns = [
                    LayoutNode::Column {
                        children: &rows,
                        gap: 6,
                    },
                    LayoutNode::Column {
                        children: &calendar_rows,
                        gap: 6,
                    },
                ];
                MeasuredLayout::measure(&LayoutNode::Strip {
                    axis: StripAxis::Horizontal,
                    children: &columns,
                    gap: 8,
                    stretch_child: 1,
                })
            })
        })
    })?;

    let inspector = FloatingPanel::install(
        &mut scene,
        &mut widgets,
        None,
        FloatingPanelSpec {
            title: "Inspector".into(),
            position: [403, 282],
            size: LogicalSize {
                width: 225,
                height: 118,
            },
            resize_minimum: Some(LogicalSize {
                width: 152,
                height: 90,
            }),
        },
    )?;
    let detail = label(
        &mut scene,
        &mut widgets,
        Some(inspector.body()),
        "Drag the title or resize grip.",
    )?;
    inspector.layout_body(
        &mut scene,
        &mut widgets,
        MeasuredLayout::measure(&leaf(detail, 164, 30))?,
    )?;

    let window = WidgetWindow {
        view: SceneWindow {
            options,
            scene,
            background: theme.workspace,
            layout: Some(layout),
        },
        widgets,
    };
    let mut inspector_visible = true;
    let handler = Box::new(move |message, scene: &mut Scene, widgets: &mut Widgets| {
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
                    "{} / {} to {} / {}",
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
            widgets.set_label(scene, path.current_node(), "Home".into())?;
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
    Ok((window, handler))
}

#[test]
fn components_build_and_inspector_toggle_works_offscreen() {
    use pixelui::{controls::ControlAction, layout::Scale};

    let (mut window, mut handler) = build().unwrap();
    let viewport = LogicalSize {
        width: window.view.options.width,
        height: window.view.options.height,
    };
    let layout = window.view.layout.as_ref().unwrap();
    for p in layout.arrange(viewport, Scale::new(1.).unwrap()).unwrap() {
        window.view.scene.set_bounds(p.node, p.bounds).unwrap();
    }
    let scene = &mut window.view.scene;
    let widgets = &mut window.widgets;
    let count = scene.paint_commands().count();
    let event = widgets
        .perform(scene, SHOW, ControlAction::Activate)
        .unwrap();
    handler(WidgetMessage::Control(event), scene, widgets).unwrap();
    assert!(scene.paint_commands().count() < count);
    let event = widgets
        .perform(scene, NOTIFY, ControlAction::Activate)
        .unwrap();
    handler(WidgetMessage::Control(event), scene, widgets).unwrap();
}
