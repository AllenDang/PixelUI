use super::*;

#[test]
fn callback_capture_revocation_notifies_without_another_input() {
    use crate::widgets::{CustomEvent, CustomInput, CustomPaint, CustomResponse, CustomWidget};
    struct Drag(bool);
    impl CustomWidget for Drag {
        fn paint(&self, _: &mut CustomPaint<'_, '_>) {}
        fn event(&mut self, event: CustomEvent) -> CustomResponse {
            match event {
                CustomEvent::Input(CustomInput {
                    input:
                        Input::PointerButton {
                            phase: Phase::Pressed,
                            ..
                        },
                    captured: true,
                    ..
                }) => {
                    self.0 = true;
                    CustomResponse::Changed
                }
                CustomEvent::Input(CustomInput {
                    input: Input::PointerMoved { .. },
                    captured: true,
                    ..
                }) => CustomResponse::Emit {
                    code: 1,
                    changed: false,
                },
                CustomEvent::CaptureLost => {
                    self.0 = false;
                    CustomResponse::Changed
                }
                _ => CustomResponse::Ignored,
            }
        }
    }
    let (mut panel, anchor) = panel("Custom capture");
    let scene = &mut panel.model.scene;
    let custom = scene.insert(scene.widget_spec(anchor).unwrap()).unwrap();
    let state = panel.widgets.as_mut().unwrap();
    state
        .widgets
        .bind_custom(scene, custom, Drag(false))
        .unwrap();
    panel
        .apply_input(Input::WindowFocused { focused: true })
        .unwrap();
    let at = |x| Input::PointerMoved {
        position: PointPx { x, y: 30 },
    };
    panel.apply_input(at(30)).unwrap();
    panel
        .apply_input(Input::PointerButton {
            button: PointerButton::Primary,
            phase: Phase::Pressed,
        })
        .unwrap();
    assert_eq!(panel.model.scene.capture_owner(), Some(custom));
    let _ = panel.model.scene.take_damage();
    panel.apply_input(at(32)).unwrap();
    let mut callback = move |event, scene: &mut Scene, widgets: &mut Widgets| {
        assert_eq!(
            event,
            WidgetMessage::Custom {
                node: custom,
                code: 1
            }
        );
        assert!(widgets.custom_widget::<Drag>(scene, custom).unwrap().0);
        scene.set_capture(None)?;
        Ok(())
    };
    assert!(panel.dispatch_widget(&mut callback).unwrap());
    let scene = &panel.model.scene;
    assert_eq!(scene.capture_owner(), None);
    let active = panel
        .widgets
        .as_ref()
        .unwrap()
        .widgets
        .custom_widget::<Drag>(scene, custom)
        .unwrap()
        .0;
    assert_eq!((active, scene.has_damage()), (false, true));
}

#[test]
fn moving_focus_clears_an_armed_button_before_the_next_input() {
    let (mut panel, button) = panel("Armed");
    panel
        .apply_input(Input::WindowFocused { focused: true })
        .unwrap();
    panel.model.scene.set_focus(Some(button)).unwrap();
    panel
        .apply_input(Input::Key {
            key: Key::Space,
            phase: Phase::Pressed,
        })
        .unwrap();
    let _ = panel.model.scene.take_damage();
    panel.widgets.as_mut().unwrap().pending = Some(control(button));
    let mut callback = |_: WidgetMessage, scene: &mut Scene, _: &mut Widgets| {
        scene.set_focus(None)?;
        Ok(())
    };
    assert!(panel.dispatch_widget(&mut callback).unwrap());
    let state = panel.widgets.as_mut().unwrap();
    // Reconciliation itself must be a no-op on the next frame.
    let _ = panel.model.scene.take_damage();
    state.widgets.reconcile_input_owners(&mut panel.model.scene);
    assert!(!panel.model.scene.has_damage());
    panel
        .apply_input(Input::Key {
            key: Key::Space,
            phase: Phase::Released,
        })
        .unwrap();
    assert!(!panel.dispatch_widget(&mut callback).unwrap());
}
