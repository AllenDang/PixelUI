//! Small retained layout helpers shared by the Gallery workspaces.

use super::panel_support::PanelNode;
use pixelui::layout::{LayoutNode, LogicalSize};
use pixelui::scene::{NodeId, RectPx, Rgba, Scene};
use pixelui::widgets::{Widget, WidgetError, Widgets};

pub(super) const EMPTY: RectPx = RectPx {
    left: 0,
    top: 0,
    right: 0,
    bottom: 0,
};
pub(super) const CLEAR: Rgba = Rgba {
    red: 0,
    green: 0,
    blue: 0,
    alpha: 0,
};

pub(super) fn label(
    scene: &mut Scene,
    widgets: &mut Widgets,
    parent: Option<NodeId>,
    text: &str,
    fill: Rgba,
) -> Result<NodeId, WidgetError> {
    let node = scene.panel_node(parent, EMPTY, [true, false, false], fill)?;
    widgets.bind(scene, node, Widget::Label { text: text.into() })?;
    Ok(node)
}

pub(super) fn leaf(node: NodeId, width: u32, height: u32) -> LayoutNode<'static> {
    LayoutNode::Leaf {
        node,
        preferred: LogicalSize { width, height },
    }
}
