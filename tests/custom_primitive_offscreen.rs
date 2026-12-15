//! Drive the independent public-API scrubber through shared retained desktop paths.
#![cfg(all(
    feature = "accessibility",
    any(
        all(target_os = "macos", feature = "macos-native-shell-experiment"),
        all(
            target_os = "linux",
            target_env = "gnu",
            feature = "linux-native-shell-experiment"
        )
    )
))]

#[path = "../tools/fixtures/gbnf/compose_custom.rs"]
mod scrubber;

use accesskit::{Action, ActionRequest, Node, NodeId, Role, TreeId};
use pixelui::{
    desktop::NativeWidgetFrame,
    input::{Input, Key, Phase, PointerButton},
    raster::ExtentPx,
    scene::PointPx,
};

const _: fn() -> Result<(), Box<dyn std::error::Error>> = scrubber::main;
const EXTENT: ExtentPx = ExtentPx {
    width: 250,
    height: 115,
};
const MARK: u32 = 0x00ec_a954;

fn slider(frame: &mut NativeWidgetFrame) -> (NodeId, Node) {
    frame
        .accessibility_tree()
        .unwrap()
        .nodes
        .into_iter()
        .find(|(_, node)| node.label() == Some("Wave position"))
        .unwrap()
}

fn read_frame(frame: &mut NativeWidgetFrame) -> Vec<u32> {
    let mut actual = Vec::new();
    frame
        .submit(None, |extent, words, area| {
            assert_eq!(extent, EXTENT);
            assert_eq!(area, EXTENT.bounds().unwrap());
            assert_eq!(words.len(), 250 * 115);
            actual.extend_from_slice(words);
            Ok(())
        })
        .unwrap();
    assert!(!actual.is_empty(), "an actual retained submit was required");
    actual
}

#[test]
fn draw_pointer_keyboard_wheel_and_ax_share_one_retained_primitive() {
    let mut frame = NativeWidgetFrame::new(scrubber::build().unwrap()).unwrap();
    frame.resize(EXTENT, 1.25).unwrap();
    frame
        .input(Input::WindowFocused { focused: true }, false)
        .unwrap();
    let (id, initial) = slider(&mut frame);
    assert_eq!(initial.role(), Role::Slider);
    let bounds = initial.bounds().unwrap();
    assert_eq!(
        (bounds.x0, bounds.y0, bounds.x1, bounds.y1),
        (0., 0., 250., 115.)
    );
    assert_eq!(initial.numeric_value(), Some(25.));
    let initial_pixels = read_frame(&mut frame);
    let marker = |value: usize| 57 * 250 + 249 * value / 100;
    assert_eq!(initial_pixels[marker(25)], MARK);

    let send = |frame: &mut NativeWidgetFrame, input| frame.input(input, false).unwrap();
    send(
        &mut frame,
        Input::PointerMoved {
            position: PointPx { x: 125, y: 57 },
        },
    );
    send(
        &mut frame,
        Input::PointerButton {
            button: PointerButton::Primary,
            phase: Phase::Pressed,
        },
    );
    send(
        &mut frame,
        Input::PointerButton {
            button: PointerButton::Primary,
            phase: Phase::Released,
        },
    );
    assert_eq!(slider(&mut frame).1.numeric_value(), Some(50.));
    assert_eq!(frame.accessibility_tree().unwrap().focus, id);
    let pointer_pixels = read_frame(&mut frame);
    assert_ne!(pointer_pixels[marker(25)], MARK);
    assert_eq!(pointer_pixels[marker(50)], MARK);

    send(
        &mut frame,
        Input::Key {
            key: Key::Right,
            phase: Phase::Pressed,
        },
    );
    assert_eq!(slider(&mut frame).1.numeric_value(), Some(55.));
    send(
        &mut frame,
        Input::Scroll {
            delta_x_px: 0,
            delta_y_px: 1,
        },
    );
    assert_eq!(slider(&mut frame).1.numeric_value(), Some(60.));
    let ax = |frame: &mut NativeWidgetFrame, action| {
        frame.accessibility_action(ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node: id,
            data: None,
        })
    };
    ax(&mut frame, Action::Increment);
    let (next_id, next) = slider(&mut frame);
    assert_eq!(next_id, id);
    assert_eq!(next.numeric_value(), Some(65.));
    assert_eq!(read_frame(&mut frame)[marker(65)], MARK);

    send(
        &mut frame,
        Input::PointerButton {
            button: PointerButton::Primary,
            phase: Phase::Pressed,
        },
    );
    send(
        &mut frame,
        Input::PointerMoved {
            position: PointPx { x: 270, y: 5 },
        },
    );
    send(
        &mut frame,
        Input::PointerButton {
            button: PointerButton::Primary,
            phase: Phase::Released,
        },
    );
    assert_eq!(slider(&mut frame).1.numeric_value(), Some(100.));
    assert!(!slider(&mut frame).1.supports_action(Action::Increment));
    assert_eq!(read_frame(&mut frame)[marker(100)], MARK);
    ax(&mut frame, Action::Click);
    ax(&mut frame, Action::Increment);
    assert_eq!(slider(&mut frame).1.numeric_value(), Some(100.));
    frame
        .submit(None, |_, _, _| {
            panic!("unadvertised actions must not schedule a submit")
        })
        .unwrap();
}
