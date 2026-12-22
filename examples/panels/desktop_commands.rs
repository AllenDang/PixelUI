use pixelui::controls::{
    ButtonStyle, ControlAction, ControlChange, ControlId, ControlKind, ControlSpec,
};
use pixelui::desktop::{WidgetWindow, run_interactive_windows};
use pixelui::input::Shortcut;
use pixelui::layout::{LayoutNode, LogicalSize, MeasuredLayout, StripAxis};
use pixelui::scene::{NodeId, NodeSpec, RectPx, Rgba, Scene};
use pixelui::widgets::{
    DialogOutcome, GroupKind, OverlayKind, OverlayPlacement, TextRole, Theme, ToolbarItem,
    ToolbarSpec, Widget, WidgetError, WidgetMessage, Widgets,
};

const SNAP: ControlId = ControlId(8001);
const RESET: ControlId = ControlId(8002);
const SETTINGS: ControlId = ControlId(8003);
const INSPECT: ControlId = ControlId(8004);
const DISABLED: ControlId = ControlId(8005);
const COMMANDS: ControlId = ControlId(8007);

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
                "PixelUI — Commands",
                [390, 280],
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
    let mut app = Demo {
        root,
        scene,
        widgets,
    };
    let compact = root.is_some();
    let bar = app.add(
        None,
        Widget::Group {
            label: "Workspace commands".into(),
            kind: GroupKind::Toolbar,
        },
        true,
    )?;
    let snap = app.add(
        Some(bar),
        control(SNAP, "Snap", ControlKind::Check { checked: false }, true),
        true,
    )?;
    let reset = app.add(
        Some(bar),
        button(RESET, "Reset", ButtonStyle::Destructive),
        true,
    )?;
    let settings = app.add(
        Some(bar),
        button(SETTINGS, "Settings", ButtonStyle::Secondary),
        true,
    )?;
    let work_area = compact
        .then(|| {
            app.add(
                None,
                Widget::Group {
                    label: "".into(),
                    kind: GroupKind::Section,
                },
                true,
            )
        })
        .transpose()?;
    let inspect = app.add(
        work_area,
        button(INSPECT, "Inspect", ButtonStyle::Secondary),
        true,
    )?;
    let more = app.add(
        Some(bar),
        button(ControlId(8006), "More >", ButtonStyle::Secondary),
        true,
    )?;
    let surface = if let Some(area) = work_area {
        area
    } else {
        app.add(
            None,
            button(COMMANDS, "RIGHT-CLICK FOR COMMANDS", ButtonStyle::Primary),
            true,
        )?
    };
    let entry = if compact {
        let commands = app.add(
            Some(surface),
            button(COMMANDS, "Commands…", ButtonStyle::Secondary),
            true,
        )?;
        let hint = app.add(Some(surface), label("Right-click in this area"), true)?;
        app.widgets.set_text_role(app.scene, hint, TextRole::Hint)?;
        Some((commands, hint))
    } else {
        None
    };
    let status = app.add(
        None,
        label(if root.is_some() {
            "Snap OFF"
        } else {
            "Snap OFF · Resize to test More"
        }),
        true,
    )?;
    if compact {
        app.widgets
            .set_text_role(app.scene, status, TextRole::Hint)?;
    }
    let tooltip = app.add(
        None,
        Widget::Tooltip {
            text: "Asks before resetting".into(),
        },
        false,
    )?;
    app.widgets.bind_tooltip(
        app.scene,
        reset,
        tooltip,
        LogicalSize {
            width: 162,
            height: 28,
        },
    )?;

    let overflow = app.add(None, Widget::Overlay(OverlayKind::Menu), false)?;
    let mut items = Vec::new();
    for (button, id, width) in [
        (snap, SNAP, 96),
        (reset, RESET, 78),
        (settings, SETTINGS, 96),
    ] {
        let entry = app.add(Some(overflow), Widget::CommandItem { id }, true)?;
        items.push(ToolbarItem {
            button,
            overflow: entry,
            width,
        });
    }
    let overflow_rows: Vec<_> = items
        .iter()
        .map(|item| leaf(item.overflow, 132, 26))
        .collect();
    app.layout(overflow, OverlayPlacement::Anchor(more), &overflow_rows)?;
    app.widgets.bind_menu_button(app.scene, more, overflow)?;
    // Both in-window headings route through the same commands as the toolbar.
    let workspace_menu = app.add(
        None,
        button(ControlId(8009), "Workspace", ButtonStyle::Secondary),
        true,
    )?;
    let view_menu = app.add(
        None,
        button(ControlId(8014), "View", ButtonStyle::Secondary),
        true,
    )?;
    for (heading, commands) in [
        (workspace_menu, &[RESET, SETTINGS][..]),
        (view_menu, &[SNAP][..]),
    ] {
        let menu = app.add(None, Widget::Overlay(OverlayKind::Menu), false)?;
        let rows = commands
            .iter()
            .map(|&id| {
                Ok(leaf(
                    app.add(Some(menu), Widget::CommandItem { id }, true)?,
                    132,
                    26,
                ))
            })
            .collect::<Result<Vec<_>, WidgetError>>()?;
        app.layout(menu, OverlayPlacement::Anchor(heading), &rows)?;
        app.widgets.bind_menu_button(app.scene, heading, menu)?;
    }
    app.widgets
        .bind_menu_bar(app.scene, &[workspace_menu, view_menu])?;
    let headings = [leaf(workspace_menu, 100, 28), leaf(view_menu, 62, 28)];
    let menu_bar = LayoutNode::Row {
        children: &headings,
        gap: 4,
    };
    app.widgets.bind_toolbar(
        app.scene,
        ToolbarSpec {
            root: bar,
            more,
            items,
            more_width: 74,
            menu_width: 132,
            row_height: 26,
        },
    )?;
    let context = app.add(None, Widget::Overlay(OverlayKind::Menu), false)?;
    let snap_entry = app.add(Some(context), Widget::CommandItem { id: SNAP }, true)?;
    let rule = app.add(Some(context), Widget::Separator, true)?;
    let branch = app.add(
        Some(context),
        button(ControlId(8008), "Workspace >", ButtonStyle::Secondary),
        true,
    )?;
    let disabled = app.add(
        Some(context),
        control(
            DISABLED,
            "Unavailable",
            ControlKind::Button(ButtonStyle::Secondary),
            false,
        ),
        true,
    )?;
    app.layout(
        context,
        OverlayPlacement::Context(surface),
        &[
            leaf(snap_entry, 160, 28),
            leaf(rule, 160, 5),
            leaf(branch, 160, 28),
            leaf(disabled, 160, 28),
        ],
    )?;
    app.widgets.bind_context_menu(app.scene, surface, context)?;
    let submenu = app.add(None, Widget::Overlay(OverlayKind::Menu), false)?;
    let reset_entry = app.add(Some(submenu), Widget::CommandItem { id: RESET }, true)?;
    let settings_entry = app.add(Some(submenu), Widget::CommandItem { id: SETTINGS }, true)?;
    app.layout(
        submenu,
        OverlayPlacement::Side(branch),
        &[leaf(reset_entry, 140, 28), leaf(settings_entry, 140, 28)],
    )?;
    app.widgets.bind_menu_button(app.scene, branch, submenu)?;
    app.widgets
        .bind_shortcut(SNAP, Shortcut::new('G', false).expect("ASCII shortcut"))?;

    let popover = app.add(None, Widget::Overlay(OverlayKind::Popup), false)?;
    let note = app.add(Some(popover), label("SNAP: Cmd/Ctrl+G"), true)?;
    app.layout(
        popover,
        OverlayPlacement::Anchor(inspect),
        &[leaf(note, 170, 32)],
    )?;
    let alert = app.dialog(
        OverlayKind::Alert,
        10,
        "Reset workspace state?",
        "Reset",
        ButtonStyle::Destructive,
    )?;
    let sheet = app.dialog(
        OverlayKind::Sheet,
        12,
        "Workspace preferences",
        "Apply",
        ButtonStyle::Primary,
    )?;
    let layout = if let Some((commands, hint)) = entry {
        let actions = [
            leaf(commands, 106, 30),
            leaf(inspect, 78, 30),
            LayoutNode::Layer { children: &[] },
        ];
        let area_rows = [
            LayoutNode::Strip {
                axis: StripAxis::Horizontal,
                children: &actions,
                stretch_child: 2,
                gap: 4,
            },
            leaf(hint, 0, 22),
        ];
        let work_layers = [
            leaf(surface, 258, 58),
            LayoutNode::Column {
                children: &area_rows,
                gap: 3,
            },
        ];
        let rows = [
            menu_bar,
            LayoutNode::Layer {
                children: &work_layers,
            },
            leaf(bar, 258, 32),
            leaf(status, 258, 26),
        ];
        MeasuredLayout::measure(&LayoutNode::Column {
            children: &rows,
            gap: 6,
        })?
    } else {
        let rows = [
            menu_bar,
            leaf(bar, 295, 32),
            leaf(inspect, 295, 32),
            leaf(surface, 295, 108),
            leaf(status, 295, 32),
        ];
        MeasuredLayout::measure(&LayoutNode::Column {
            children: &rows,
            gap: 6,
        })?
    };
    Ok((
        layout,
        Box::new(move |message, scene, widgets| {
            match message {
                WidgetMessage::Control(event) => match (event.control, event.change) {
                    (SNAP, ControlChange::Checked(on)) => widgets.set_label(
                        scene,
                        status,
                        format!("Snap {}", if on { "ON" } else { "OFF" }),
                    )?,
                    (RESET, ControlChange::Activated) => widgets.open_overlay(scene, alert)?,
                    (SETTINGS, ControlChange::Activated) => widgets.open_overlay(scene, sheet)?,
                    (INSPECT, ControlChange::Activated) => widgets.open_overlay(scene, popover)?,
                    (COMMANDS, ControlChange::Activated) if compact => {
                        widgets.open_overlay(scene, context)?
                    }
                    _ => (),
                },
                WidgetMessage::DialogResolved { node, outcome } => {
                    let text = if node == alert && outcome == DialogOutcome::Accepted {
                        if widgets.state(SNAP).is_some_and(|state| {
                            state.kind == (ControlKind::Check { checked: true })
                        }) {
                            widgets.perform(scene, SNAP, ControlAction::Activate)?;
                        }
                        "Reset accepted · Snap OFF"
                    } else if node == sheet && outcome == DialogOutcome::Accepted {
                        "Preferences applied"
                    } else if outcome == DialogOutcome::Cancelled {
                        "Cancelled"
                    } else {
                        "Dismissed"
                    };
                    widgets.set_label(scene, status, text.into())?;
                }
                _ => (),
            }
            Ok(())
        }),
    ))
}

struct Demo<'a> {
    root: Option<NodeId>,
    scene: &'a mut Scene,
    widgets: &'a mut Widgets,
}
impl Demo<'_> {
    fn add(
        &mut self,
        parent: Option<NodeId>,
        widget: Widget,
        visible: bool,
    ) -> Result<NodeId, WidgetError> {
        let input = matches!(widget, Widget::Control { .. } | Widget::CommandItem { .. });
        let context_surface = matches!(
            widget,
            Widget::Group {
                kind: GroupKind::Section,
                ..
            }
        );
        let floating = matches!(widget, Widget::Overlay(_) | Widget::Tooltip { .. });
        let node = self.scene.insert(NodeSpec {
            parent: if floating { None } else { parent.or(self.root) },
            bounds: RectPx {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            visible,
            hit_testable: input || context_surface,
            focusable: input,
            fill: Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            },
        })?;
        self.widgets.bind(self.scene, node, widget)?;
        Ok(node)
    }
    fn layout(
        &mut self,
        root: NodeId,
        placement: OverlayPlacement,
        children: &[LayoutNode<'_>],
    ) -> Result<(), Box<dyn std::error::Error>> {
        let layout = MeasuredLayout::measure(&LayoutNode::Column { children, gap: 2 })?;
        self.widgets
            .layout_overlay(self.scene, root, placement, layout)?;
        Ok(())
    }
    fn dialog(
        &mut self,
        kind: OverlayKind,
        id: u32,
        title: &str,
        accept: &str,
        style: ButtonStyle,
    ) -> Result<NodeId, Box<dyn std::error::Error>> {
        let root = self.add(None, Widget::Overlay(kind), false)?;
        let header = self.add(Some(root), label(title), true)?;
        let yes = self.add(
            Some(root),
            button(ControlId(8000 + id), accept, style),
            true,
        )?;
        let no = self.add(
            Some(root),
            button(ControlId(8000 + id + 1), "Cancel", ButtonStyle::Secondary),
            true,
        )?;
        self.layout(
            root,
            if kind == OverlayKind::Sheet {
                OverlayPlacement::Sheet
            } else {
                OverlayPlacement::Center
            },
            &[
                leaf(header, 230, 30),
                LayoutNode::Row {
                    children: &[leaf(yes, 112, 30), leaf(no, 112, 30)],
                    gap: 4,
                },
            ],
        )?;
        self.widgets
            .bind_dialog_button(self.scene, root, yes, DialogOutcome::Accepted)?;
        self.widgets
            .bind_dialog_button(self.scene, root, no, DialogOutcome::Cancelled)?;
        Ok(root)
    }
}

fn label(text: &str) -> Widget {
    Widget::Label { text: text.into() }
}
fn button(id: ControlId, label: &str, style: ButtonStyle) -> Widget {
    control(id, label, ControlKind::Button(style), true)
}
fn control(id: ControlId, label: &str, kind: ControlKind, enabled: bool) -> Widget {
    Widget::Control {
        id,
        spec: ControlSpec { kind, enabled },
        label: label.into(),
        skin: None,
    }
}
fn leaf(node: NodeId, width: u32, height: u32) -> LayoutNode<'static> {
    LayoutNode::Leaf {
        node,
        preferred: LogicalSize { width, height },
    }
}
