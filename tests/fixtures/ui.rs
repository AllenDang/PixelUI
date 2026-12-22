//! Small, public-API-only assembly helpers for the independent consumer cases.

use pixelui::{
    WindowOptions,
    controls::{ButtonStyle, ControlId, ControlKind, ControlSpec},
    desktop::{SceneWindow, WidgetWindow},
    layout::{LayoutNode, LogicalSize, MeasuredLayout},
    scene::{NodeId, NodeSpec, RectPx, Rgba, Scene},
    widgets::{Theme, Widget, WidgetError, Widgets},
};

pub fn empty_scene() -> Result<Scene, pixelui::scene::SceneError> {
    Scene::new(RectPx {
        left: 0,
        top: 0,
        right: 420,
        bottom: 320,
    })
}

pub fn slot(
    scene: &mut Scene,
    parent: Option<NodeId>,
    visible: bool,
    interactive: bool,
) -> Result<NodeId, WidgetError> {
    Ok(scene.insert(NodeSpec {
        parent,
        visible,
        hit_testable: interactive,
        focusable: interactive,
        bounds: RectPx {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        fill: Rgba {
            red: 0,
            green: 0,
            blue: 0,
            alpha: 0,
        },
    })?)
}

pub fn button(id: ControlId, label: &str) -> Widget {
    Widget::Control {
        id,
        label: label.into(),
        skin: None,
        spec: ControlSpec {
            enabled: true,
            kind: ControlKind::Button(ButtonStyle::Primary),
        },
    }
}

pub fn leaf(node: NodeId, width: u32, height: u32) -> LayoutNode<'static> {
    LayoutNode::Leaf {
        node,
        preferred: LogicalSize { width, height },
    }
}

pub fn window(
    title: &str,
    theme: Theme,
    scene: Scene,
    widgets: Widgets,
    layout: MeasuredLayout,
) -> WidgetWindow {
    WidgetWindow {
        view: SceneWindow {
            options: WindowOptions {
                title: title.into(),
                width: 420,
                height: 320,
            },
            scene,
            layout: Some(layout),
            background: theme.workspace,
        },
        widgets,
    }
}
