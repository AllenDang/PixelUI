use pixelui::input::{Input, InputState, Key, Phase, PointerButton};
use pixelui::scene::{FocusDirection, NodeSpec, PointPx, RectPx, Rgba, Scene, SceneError};

fn main() -> Result<(), SceneError> {
    let viewport = RectPx {
        left: 0,
        top: 0,
        right: 20,
        bottom: 10,
    };
    let mut scene = Scene::new(viewport)?;
    let node = NodeSpec {
        parent: None,
        bounds: RectPx {
            right: 10,
            ..viewport
        },
        fill: Rgba {
            red: 10,
            green: 70,
            blue: 90,
            alpha: 255,
        },
        visible: true,
        hit_testable: true,
        focusable: true,
    };
    let first = scene.insert(node)?;
    let modal = scene.insert(NodeSpec {
        bounds: RectPx {
            left: 10,
            ..viewport
        },
        ..node
    })?;
    let mut input = InputState::default();
    input.apply(&mut scene, Input::WindowFocused { focused: true });
    input.apply(
        &mut scene,
        Input::PointerMoved {
            position: PointPx { x: 3, y: 3 },
        },
    );
    let press = input.apply(
        &mut scene,
        Input::PointerButton {
            button: PointerButton::Primary,
            phase: Phase::Pressed,
        },
    );
    assert_eq!(press.target, Some(first));
    assert_eq!(scene.capture_owner(), Some(first));
    input.apply(&mut scene, Input::PointerLeft);
    let release = input.apply(
        &mut scene,
        Input::PointerButton {
            button: PointerButton::Primary,
            phase: Phase::Released,
        },
    );
    assert_eq!(release.released_capture, Some(first));
    scene.set_modal(Some(modal))?;
    let tab = input.apply(
        &mut scene,
        Input::Key {
            key: Key::Tab(FocusDirection::Forward),
            phase: Phase::Pressed,
        },
    );
    assert_eq!(tab.focus, Some(modal));
    scene.set_modal(None)?;
    assert_eq!(scene.focus(), Some(first));
    Ok(())
}
