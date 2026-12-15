use super::*;
use crate::input::{Input, Key, Phase, Routing};

fn setup() -> (Scene, Widgets) {
    let rect = RectPx {
        left: 0,
        top: 0,
        right: 460,
        bottom: 380,
    };
    (
        Scene::new(rect).unwrap(),
        Widgets::new(Theme::default()).unwrap(),
    )
}

fn date(year: u16, month: u8, day: u8) -> CivilDate {
    CivilDate::new(CivilMonth::new(year, month).unwrap(), day).unwrap()
}

#[test]
fn date_browsing_is_not_selection_and_independent_mounted_values_do_not_leak() {
    let (mut scene, mut widgets) = setup();
    let initial = date(2000, 2, 29);
    let spec = PickerSpec::Date {
        value: initial,
        week_start: Weekday::Sunday,
    };
    let first = widgets.mount_picker(&mut scene, None, spec).unwrap();
    let second = widgets.mount_picker(&mut scene, None, spec).unwrap();
    let Model::Date(first_model) = &widgets.pickers.get(&first.node).unwrap().model else {
        panic!()
    };
    let next = first_model.navigation[1];
    let last = first_model.days.last().unwrap().id;
    assert_ne!(next.id, last);
    let browse = widgets
        .emit(&mut scene, next.id, ControlAction::Activate)
        .unwrap()
        .unwrap();
    assert_eq!(widgets.control_message(&mut scene, browse).unwrap(), None);
    assert_eq!(
        widgets.picker_value(&scene, first.node),
        Some(PickerValue::Date(initial))
    );
    let Model::Date(model) = &widgets.pickers.get(&first.node).unwrap().model else {
        panic!()
    };
    let chosen = date(2000, 3, 1);
    let index = model
        .shown
        .cells(model.week_start)
        .iter()
        .position(|day| *day == Some(chosen))
        .unwrap();
    let control = model.days[index];
    let event = widgets
        .emit(&mut scene, control.id, ControlAction::Activate)
        .unwrap()
        .unwrap();
    assert_eq!(
        widgets.control_message(&mut scene, event).unwrap(),
        Some(WidgetMessage::PickerChanged {
            node: first.node,
            change: PickerChange::Date(chosen)
        })
    );
    assert_eq!(
        widgets.picker_value(&scene, second.node),
        Some(PickerValue::Date(initial))
    );
    scene.remove(first.node).unwrap();
    assert_eq!(widgets.picker_value(&scene, first.node), None);
    assert_eq!(
        widgets.picker_value(&scene, second.node),
        Some(PickerValue::Date(initial))
    );
}

#[test]
fn programmatic_time_replacement_updates_steppers_and_rejects_other_picker_types() {
    let (mut scene, mut widgets) = setup();
    let time = |hour, minute| CivilTime::new(hour, minute).unwrap();
    let initial = time(9, 20);
    let picker = widgets
        .mount_picker(&mut scene, None, PickerSpec::Time(initial))
        .unwrap();
    assert!(matches!(
        widgets.set_picker_value(&mut scene, picker.node, PickerValue::Color(TRANSPARENT)),
        Err(WidgetError::IncompatibleProperty { .. })
    ));
    assert_eq!(
        widgets.picker_value(&scene, picker.node),
        Some(PickerValue::Time(initial))
    );
    assert!(
        widgets
            .set_picker_value(&mut scene, picker.node, PickerValue::Time(time(23, 58)))
            .is_ok()
    );
    let Model::Time(state) = &widgets.pickers.get(&picker.node).unwrap().model else {
        panic!()
    };
    let minute = state.minute.id;
    assert_eq!(
        widgets.state(state.hour.id).unwrap().kind,
        ControlKind::Stepper(range(23, 23))
    );
    let event = widgets
        .emit(
            &mut scene,
            minute,
            ControlAction::Step(StepDirection::Increase),
        )
        .unwrap()
        .unwrap();
    assert_eq!(
        widgets.control_message(&mut scene, event).unwrap(),
        Some(WidgetMessage::PickerChanged {
            node: picker.node,
            change: PickerChange::Time(time(23, 59))
        })
    );
    assert_eq!(
        widgets
            .emit(
                &mut scene,
                minute,
                ControlAction::Step(StepDirection::Increase)
            )
            .unwrap(),
        None
    );
}

#[test]
fn color_escape_restores_the_committed_color_and_emits_cancel_once() {
    let (mut scene, mut widgets) = setup();
    let original = Rgba {
        red: 100,
        alpha: 255,
        ..TRANSPARENT
    };
    let picker = widgets
        .mount_picker(
            &mut scene,
            None,
            PickerSpec::Color {
                value: original,
                palette: &[],
            },
        )
        .unwrap();
    let Model::Color(state) = &widgets.pickers.get(&picker.node).unwrap().model else {
        panic!()
    };
    let red = state.channels[0].0;
    let edit = widgets
        .emit(&mut scene, red.id, ControlAction::SetValue(8))
        .unwrap()
        .unwrap();
    assert_eq!(
        widgets.control_message(&mut scene, edit).unwrap(),
        Some(WidgetMessage::PickerChanged {
            node: picker.node,
            change: PickerChange::Color(ColorChange::Preview(Rgba { red: 8, ..original }))
        })
    );
    assert_eq!(
        widgets.picker_value(&scene, picker.node),
        Some(PickerValue::Color(original))
    );
    let key = Input::Key {
        key: Key::Escape,
        phase: Phase::Pressed,
    };
    let route = Routing {
        target: Some(red.node),
        focus: Some(red.node),
        focus_changed: false,
        released_capture: None,
    };
    assert_eq!(
        widgets.dispatch(&mut scene, key, route, None, 1.).unwrap(),
        Some(WidgetMessage::PickerChanged {
            node: picker.node,
            change: PickerChange::Color(ColorChange::Cancelled(original))
        })
    );
    assert_eq!(
        widgets.dispatch(&mut scene, key, route, None, 1.).unwrap(),
        None
    );
    assert_eq!(
        widgets.state(red.id).unwrap().kind,
        ControlKind::Slider(range(255, 100))
    );
}

#[test]
fn programmatic_color_preview_is_quiet_and_does_not_change_saved_color() {
    let (mut scene, mut widgets) = setup();
    let initial = Rgba {
        red: 255,
        alpha: 255,
        ..TRANSPARENT
    };
    let sampled = Rgba {
        red: 18,
        green: 52,
        blue: 86,
        alpha: 128,
    };
    let picker = widgets
        .mount_picker(
            &mut scene,
            None,
            PickerSpec::Color {
                value: initial,
                palette: &[],
            },
        )
        .unwrap();
    assert_eq!(
        widgets
            .preview_picker_color(&mut scene, picker.node, sampled)
            .unwrap(),
        Some(ColorChange::Preview(sampled))
    );
    assert_eq!(
        widgets
            .preview_picker_color(&mut scene, picker.node, sampled)
            .unwrap(),
        None
    );
    assert_eq!(
        widgets.picker_value(&scene, picker.node),
        Some(PickerValue::Color(initial))
    );
    assert_eq!(
        widgets
            .picker_event(
                &mut scene,
                picker.node,
                Part::Apply,
                ControlChange::Activated
            )
            .unwrap(),
        Some(WidgetMessage::PickerChanged {
            node: picker.node,
            change: PickerChange::Color(ColorChange::Committed(sampled))
        })
    );
    assert_eq!(
        widgets.picker_value(&scene, picker.node),
        Some(PickerValue::Color(sampled))
    );
    scene.remove(picker.node).unwrap();
    assert!(matches!(
        widgets.preview_picker_color(&mut scene, picker.node, initial),
        Err(WidgetError::UnknownNode { .. })
    ));
}
