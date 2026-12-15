//! Shared retained-frame test driver. No native services or windows are started.

use accesskit::Node;
#[cfg(target_os = "macos")]
use pixelui::{desktop::DesktopError, text::TextClipboard};
use pixelui::{
    desktop::NativeWidgetFrame,
    input::{Input, Phase, PointerButton},
    raster::ExtentPx,
    scene::PointPx,
};

#[cfg(target_os = "macos")]
pub(super) struct NoClipboard;
#[cfg(target_os = "macos")]
impl TextClipboard for NoClipboard {
    type Error = DesktopError;
    fn read_text(&mut self) -> Result<Option<String>, Self::Error> {
        panic!("unexpected clipboard read")
    }
    fn write_text(&mut self, _: &str) -> Result<(), Self::Error> {
        panic!("unexpected clipboard write")
    }
}

pub(super) fn find(frame: &mut NativeWidgetFrame, matches: impl Fn(&Node) -> bool) -> Option<Node> {
    frame
        .accessibility_tree()
        .unwrap()
        .nodes
        .into_iter()
        .find_map(|(_, node)| matches(&node).then_some(node))
}

pub(super) fn center(node: Node) -> PointPx {
    let bounds = node.bounds().unwrap();
    PointPx {
        x: ((bounds.x0 + bounds.x1) / 2.) as i32,
        y: ((bounds.y0 + bounds.y1) / 2.) as i32,
    }
}

pub(super) fn resize(frame: &mut NativeWidgetFrame, width: u32) {
    frame.resize(ExtentPx { width, height: 320 }, 1.).unwrap();
}

pub(super) fn send(frame: &mut NativeWidgetFrame, input: Input) {
    frame.input(input, false).unwrap();
}

pub(super) fn primary(frame: &mut NativeWidgetFrame, phase: Phase) {
    send(
        frame,
        Input::PointerButton {
            button: PointerButton::Primary,
            phase,
        },
    );
}

pub(super) fn move_to(frame: &mut NativeWidgetFrame, position: PointPx) {
    send(frame, Input::PointerMoved { position });
}

pub(super) fn click(frame: &mut NativeWidgetFrame, at: PointPx) {
    move_to(frame, at);
    primary(frame, Phase::Pressed);
    primary(frame, Phase::Released);
}
