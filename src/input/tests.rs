use super::*;
use crate::scene::{NodeSpec, RectPx, Rgba};

fn model() -> (Scene, NodeId, NodeId) {
    let full = RectPx {
        left: 0,
        top: 0,
        right: 20,
        bottom: 10,
    };
    let mut scene = Scene::new(full).unwrap();
    let first = scene
        .insert(NodeSpec {
            parent: None,
            bounds: RectPx { right: 10, ..full },
            fill: Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 255,
            },
            visible: true,
            hit_testable: true,
            focusable: true,
        })
        .unwrap();
    let second = scene
        .insert(NodeSpec {
            parent: None,
            bounds: RectPx { left: 10, ..full },
            fill: Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 255,
            },
            visible: true,
            hit_testable: true,
            focusable: true,
        })
        .unwrap();
    (scene, first, second)
}

fn press(phase: Phase) -> Input {
    Input::PointerButton {
        button: PointerButton::Primary,
        phase,
    }
}

#[test]
fn delivered_release_is_routed_to_capture_before_releasing_capture() {
    let (mut scene, first, second) = model();
    let mut input = InputState::default();
    input.apply(&mut scene, Input::WindowFocused { focused: true });
    input.apply(
        &mut scene,
        Input::PointerMoved {
            position: PointPx { x: 3, y: 3 },
        },
    );
    let down = input.apply(&mut scene, press(Phase::Pressed));
    assert_eq!(down.focus, Some(first));
    assert!(down.focus_changed);
    assert_eq!(scene.capture_owner(), Some(first));
    let move_to_second = Input::PointerMoved {
        position: PointPx { x: 17, y: 3 },
    };
    assert_eq!(input.apply(&mut scene, move_to_second).target, Some(first));
    let up = input.apply(&mut scene, press(Phase::Released));
    assert_eq!(up.target, Some(first));
    assert_eq!(up.released_capture, Some(first));
    assert_eq!(input.apply(&mut scene, move_to_second).target, Some(second));
}

#[test]
fn windows_do_not_share_capture_and_late_release_after_blur_is_ignored() {
    let (mut a, a_first, _) = model();
    let (mut b, b_first, _) = model();
    let (mut a_input, mut b_input) = (InputState::default(), InputState::default());
    let focus = Input::WindowFocused { focused: true };
    let move_event = Input::PointerMoved {
        position: PointPx { x: 4, y: 4 },
    };
    a_input.apply(&mut a, focus);
    a_input.apply(&mut a, move_event);
    a_input.apply(&mut a, press(Phase::Pressed));
    let blur = a_input.apply(&mut a, Input::WindowFocused { focused: false });
    assert_eq!(blur.released_capture, Some(a_first));
    assert_eq!(blur.focus, None);
    assert_eq!(a_input.apply(&mut a, press(Phase::Released)).target, None);
    assert_eq!(b_input.apply(&mut b, move_event).target, None);
    b_input.apply(&mut b, focus);
    assert_eq!(
        b_input.apply(&mut b, press(Phase::Pressed)).target,
        Some(b_first)
    );
    assert_eq!(b.capture_owner(), Some(b_first));
    a.remove(a_first).unwrap();
    assert_eq!(a_input.apply(&mut a, focus).focus, None);
    assert_eq!(b.focus(), Some(b_first));
}

#[test]
fn tab_moves_focus_only_on_press_and_window_focus_restores_live_owner() {
    let (mut scene, first, second) = model();
    let mut input = InputState::default();
    let focus = Input::WindowFocused { focused: true };
    input.apply(&mut scene, focus);
    let forward = Key::Tab(FocusDirection::Forward);
    let backward = Key::Tab(FocusDirection::Backward);
    assert_eq!(
        input
            .apply(
                &mut scene,
                Input::Key {
                    key: forward,
                    phase: Phase::Pressed
                }
            )
            .focus,
        Some(first)
    );
    assert_eq!(
        input
            .apply(
                &mut scene,
                Input::Key {
                    key: forward,
                    phase: Phase::Released
                }
            )
            .focus,
        Some(first)
    );
    let key = Input::Key {
        key: backward,
        phase: Phase::Pressed,
    };
    assert_eq!(input.apply(&mut scene, key).focus, Some(second));
    input.apply(&mut scene, Input::WindowFocused { focused: false });
    assert_eq!(input.apply(&mut scene, key).target, None);
    assert_eq!(input.apply(&mut scene, focus).focus, Some(second));
}
