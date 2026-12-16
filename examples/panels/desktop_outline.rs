use super::panel_support::PanelNode;
use pixelui::controls::{ControlChange, ControlId, ControlKind, ControlSpec};
use pixelui::desktop::{WidgetWindow, run_interactive_windows};
use pixelui::layout::{LayoutNode, LogicalSize, MeasuredLayout, SplitPosition, StripAxis};
use pixelui::scene::{NodeId, RectPx, Rgba, Scene};
use pixelui::widgets::{
    GroupKind, LabelFormat, LabelLayout, LabelOverflow, OutlineChange, OutlineItem, OutlineModel,
    OutlineView, RowKey, Splitter, TextRole, Theme, Widget, WidgetError, WidgetMessage, Widgets,
};
#[cfg(feature = "text-widgets")]
use pixelui::widgets::{TreePickerMode, TreePickerSpec};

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
                "PixelUI — Outline",
                [480, 292],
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
    let mut make_node = |parent: Option<NodeId>, interactive| {
        scene.panel_node(
            parent.or(root),
            bounds,
            [true, interactive, interactive],
            Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            },
        )
    };
    let info = make_node(None, false)?;
    let toggle = make_node(None, true)?;
    let container = make_node(None, false)?;
    let outline = make_node(Some(container), true)?;
    let grip = make_node(Some(container), true)?;
    let inspector = make_node(Some(container), false)?;
    let detail = make_node(Some(inspector), false)?;
    let compact = root.is_some();
    let axis = if compact {
        StripAxis::Vertical
    } else {
        StripAxis::Horizontal
    };
    let position = SplitPosition::new(if compact { 7_950 } else { 6_800 })?;
    let mut saved_share = position.basis_points();
    let inspector_control = ControlId(6001);
    widgets.bind(
        scene,
        toggle,
        Widget::Control {
            id: inspector_control,
            label: "Inspector".into(),
            spec: ControlSpec {
                kind: ControlKind::Toggle { checked: true },
                enabled: true,
            },
            skin: None,
        },
    )?;
    widgets.bind(
        scene,
        grip,
        Widget::Splitter(Splitter::new(container, axis, position.clone())),
    )?;
    widgets.bind(
        scene,
        inspector,
        Widget::Group {
            label: "".into(),
            kind: GroupKind::Section,
        },
    )?;
    widgets.bind(
        scene,
        detail,
        Widget::Label {
            text: if compact {
                "Select a row to inspect"
            } else {
                "Select a row"
            }
            .into(),
        },
    )?;
    let mut items = Vec::new();
    for group in 1..=16 {
        let parent = RowKey(group * 1000);
        items.push(OutlineItem {
            key: parent,
            parent: None,
            label: format!("Collection {group}"),
            expanded: group == 1,
        });
        for branch in 0..8 {
            let key = RowKey(parent.0 + 100 + branch * 64);
            items.push(OutlineItem {
                key,
                parent: Some(parent),
                label: format!("Folder {}", branch + 1),
                expanded: branch == 0,
            });
            for index in 1..=32 {
                items.push(OutlineItem {
                    key: RowKey(key.0 + index),
                    parent: Some(key),
                    label: format!("File {index:02}"),
                    expanded: false,
                });
            }
        }
    }
    widgets.bind(
        scene,
        outline,
        Widget::Outline(Box::new(OutlineView::new(OutlineModel::new(items)?, 23)?)),
    )?;
    widgets.bind(
        scene,
        info,
        Widget::Label {
            text: if root.is_some() {
                "← / → expand"
            } else {
                "Expand: triangle or Left / Right"
            }
            .into(),
        },
    )?;
    if root.is_some() {
        widgets.set_text_role(scene, outline, TextRole::Body)?;
        widgets.set_text_role(scene, info, TextRole::Hint)?;
        widgets.set_text_role(scene, detail, TextRole::Body)?;
        widgets.set_text_role(scene, toggle, TextRole::Body)?;
        widgets.format_label(
            scene,
            detail,
            LabelFormat {
                layout: LabelLayout {
                    overflow: LabelOverflow::Wrap,
                    ..LabelLayout::default()
                },
                icon: None,
            },
        )?;
    }
    let leaf = |node, width, height| LayoutNode::Leaf {
        node,
        preferred: LogicalSize { width, height },
    };
    let [width, hint, toggle_width] = if compact {
        [400, 96, 109]
    } else {
        [480, 300, 170]
    };
    let toolbar = [leaf(info, hint, 26), leaf(toggle, toggle_width, 26)];
    let [first, second, divider] = if compact {
        [(width, 123), (width, 36), (width, 7)]
    } else {
        [(300, 264), (173, 264), (7, 264)]
    };
    let inspector_layers = [
        leaf(inspector, second.0, second.1),
        leaf(detail, second.0, second.1),
    ];
    let panes = [
        leaf(outline, first.0, first.1),
        leaf(grip, divider.0, divider.1),
        LayoutNode::Layer {
            children: &inspector_layers,
        },
    ];
    let content = [
        leaf(container, width, if compact { 166 } else { 264 }),
        LayoutNode::Split {
            axis,
            children: &panes,
            position: &position,
            minimum: [108, 0],
        },
    ];
    let children = [
        LayoutNode::Strip {
            axis: StripAxis::Horizontal,
            stretch_child: 0,
            children: &toolbar,
            gap: 3,
        },
        LayoutNode::Layer { children: &content },
    ];
    #[cfg(feature = "text-widgets")]
    let picks = if compact {
        let options = || {
            [
                (1, None, "Project"),
                (2, Some(1), "Sprites"),
                (3, Some(2), "Lantern PNG"),
                (4, Some(2), "Moth PNG"),
                (5, Some(1), "Brush presets"),
                (6, Some(5), "Pencil"),
            ]
            .into_iter()
            .map(|(key, parent, label)| OutlineItem {
                key: RowKey(key),
                parent: parent.map(RowKey),
                label: label.into(),
                expanded: key == 1,
            })
            .collect()
        };
        let mut tree = widgets.mount_tree_picker(
            scene,
            root,
            "Tree pick",
            TreePickerSpec {
                items: options(),
                mode: TreePickerMode::Tree,
                allow_branches: false,
                selected: None,
            },
        )?;
        let mut cascade = widgets.mount_tree_picker(
            scene,
            root,
            "Cascade",
            TreePickerSpec {
                items: options(),
                mode: TreePickerMode::Cascade,
                allow_branches: true,
                selected: None,
            },
        )?;
        for picker in [&mut tree, &mut cascade] {
            picker.preferred.width = 98;
        }
        Some([tree.layout(), cascade.layout()])
    } else {
        None
    };
    #[cfg(feature = "text-widgets")]
    let children = {
        let mut children = Vec::from(children);
        if let Some(picks) = &picks {
            children.push(LayoutNode::Row {
                children: picks,
                gap: 2,
            });
        }
        children
    };
    let layout = MeasuredLayout::measure(&LayoutNode::Strip {
        axis: StripAxis::Vertical,
        children: &children,
        gap: 2,
        stretch_child: 1,
    })?;
    Ok((
        layout,
        Box::new(move |event, scene, widgets| {
            if let WidgetMessage::OutlineChanged { node, change } = event
                && node == outline
            {
                let status = match change {
                    OutlineChange::Selected(key) => format!("Selected key {}", key.0),
                    OutlineChange::Expanded { key, expanded, .. } => format!(
                        "{} {}",
                        if expanded { "Expanded" } else { "Collapsed" },
                        key.0
                    ),
                    OutlineChange::Unchanged => return Ok(()),
                };
                widgets.set_label(scene, detail, status)?;
            }
            if let WidgetMessage::Control(event) = event
                && event.control == inspector_control
                && let ControlChange::Checked(visible) = event.change
            {
                if !visible {
                    saved_share = position.basis_points();
                }
                scene
                    .set_visible(inspector, visible)
                    .map_err(WidgetError::Scene)?;
                scene
                    .set_visible(grip, visible)
                    .map_err(WidgetError::Scene)?;
                widgets.set_split_share(scene, grip, if visible { saved_share } else { 10_000 })?;
            }
            Ok(())
        }),
    ))
}
