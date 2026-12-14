//! The same public caller tests both routes without touching a window server.
#[path = "../examples/window_set.rs"]
pub mod window_set;

use pixelui::{
    desktop::{SceneAppError, run_desktop_windows},
    scene::{NodeSpec, RectPx, Rgba},
    widgets::{Widget, WidgetError},
};
use window_set::panel;

#[test]
fn no_windows_fails_before_callbacks_or_native_setup() {
    assert!(matches!(
        run_desktop_windows(Vec::new(), |_, _, _, _| unreachable!()),
        Err(SceneAppError::NoWindows)
    ));
}

#[test]
fn size_error_refers_to_the_original_window_order() {
    let windows = vec![panel("First", 80).unwrap(), panel("Zero width", 0).unwrap()];
    assert!(matches!(
        run_desktop_windows(windows, |_, _, _, _| unreachable!()),
        Err(SceneAppError::WindowSizeZero { index: 1 })
    ));
}

#[test]
fn binding_errors_from_any_initial_window_precede_size_errors() {
    let mut owner = panel("Node owner", 90).unwrap();
    let mut foreign = panel("Foreign scene", 90).unwrap();
    let bounds = RectPx {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let node = owner
        .view
        .scene
        .insert(NodeSpec {
            parent: None,
            bounds,
            visible: true,
            hit_testable: false,
            focusable: false,
            fill: Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            },
        })
        .unwrap();
    foreign
        .widgets
        .bind(
            &owner.view.scene,
            node,
            Widget::Label {
                text: "foreign".into(),
            },
        )
        .unwrap();
    let windows = vec![panel("Zero width", 0).unwrap(), foreign];
    assert!(matches!(
        run_desktop_windows(windows, |_, _, _, _| unreachable!()),
        Err(SceneAppError::Widget(WidgetError::UnknownNode { node: actual })) if actual == node
    ));
}

#[cfg(feature = "appkit")]
#[test]
fn a_worker_thread_cannot_start_an_appkit_loop() {
    // The closure and both models stay on the worker; only the rejection is sent back.
    assert!(
        std::thread::spawn(|| {
            let ready = panel("Worker", 80).unwrap();
            matches!(
                run_desktop_windows(vec![ready], |_, _, _, _| unreachable!()),
                Err(SceneAppError::EventLoop(_))
            )
        })
        .join()
        .unwrap()
    );
}
