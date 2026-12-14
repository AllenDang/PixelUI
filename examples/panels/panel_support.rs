use pixelui::{
    WindowOptions,
    desktop::SceneWindow,
    layout::MeasuredLayout,
    raster::Rgb,
    scene::{NodeId, NodeSpec, RectPx, Rgba, Scene, SceneError},
    widgets::{Theme, Widgets},
};
use std::error::Error;
const EMPTY: RectPx = RectPx {
    left: 0,
    top: 0,
    right: 0,
    bottom: 0,
};

pub(super) fn setup(theme: Theme) -> Result<(Scene, Widgets), Box<dyn Error>> {
    Ok((Scene::new(EMPTY)?, Widgets::new(theme)?))
}

pub trait PanelNode {
    fn panel_node(
        &mut self,
        parent: Option<NodeId>,
        bounds: RectPx,
        flags: [bool; 3],
        fill: Rgba,
    ) -> Result<NodeId, SceneError>;
}

impl PanelNode for Scene {
    fn panel_node(
        &mut self,
        parent: Option<NodeId>,
        bounds: RectPx,
        [visible, hit_testable, focusable]: [bool; 3],
        fill: Rgba,
    ) -> Result<NodeId, SceneError> {
        self.insert(NodeSpec {
            parent,
            bounds,
            visible,
            hit_testable,
            focusable,
            fill,
        })
    }
}

pub(super) fn view(
    title: &str,
    [width, height]: [u32; 2],
    scene: Scene,
    layout: MeasuredLayout,
    background: Rgb,
) -> SceneWindow {
    SceneWindow {
        options: WindowOptions {
            title: title.into(),
            width,
            height,
        },
        scene,
        layout: Some(layout),
        background,
    }
}
