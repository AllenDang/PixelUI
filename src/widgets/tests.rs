use super::control_input::slider_value_at;
use super::*;
use crate::{input::InputState, raster::Canvas, scene::NodeSpec};

fn bounds(left: i32, right: i32) -> RectPx {
    RectPx {
        left,
        right,
        top: 0,
        bottom: 32,
    }
}

fn node(scene: &mut Scene, rect: RectPx, clickable: bool) -> NodeId {
    scene
        .insert(NodeSpec {
            parent: None,
            bounds: rect,
            fill: color(0, 0, 0),
            visible: true,
            hit_testable: clickable,
            focusable: clickable,
        })
        .unwrap()
}

fn control(id: u32, kind: ControlKind) -> Widget {
    Widget::Control {
        id: ControlId(id),
        spec: ControlSpec {
            kind,
            enabled: true,
        },
        label: "测试".into(),
        skin: None,
    }
}

fn route(
    widgets: &mut Widgets,
    scene: &mut Scene,
    input: &mut InputState,
    event: Input,
) -> Option<WidgetEvent> {
    let route = input.apply(scene, event);
    widgets
        .input(scene, event, route, input.pointer(), 1.)
        .unwrap()
}

fn mouse(phase: Phase) -> Input {
    Input::PointerButton {
        button: PointerButton::Primary,
        phase,
    }
}

fn moved(x: i32) -> Input {
    Input::PointerMoved {
        position: PointPx { x, y: 8 },
    }
}

#[test]
fn managed_binding_rejects_either_missing_input_flag_and_scoped_handles_do_not_alias() {
    let mut scene = Scene::new(bounds(0, 120)).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let kind = ControlKind::Button(crate::controls::ButtonStyle::Primary);
    for (hit_testable, focusable) in [(false, true), (true, false), (false, false)] {
        let slot = scene
            .insert(NodeSpec {
                parent: None,
                bounds: bounds(0, 30),
                fill: color(0, 0, 0),
                visible: true,
                hit_testable,
                focusable,
            })
            .unwrap();
        let expected = if focusable {
            crate::scene::SceneError::NotCapturable { node: slot }
        } else {
            crate::scene::SceneError::NotFocusable { node: slot }
        };
        assert!(
            matches!(widgets.bind_managed(&scene, slot, control(1, kind)), Err(WidgetError::Scene(actual)) if actual == expected)
        );
    }
    let source = node(&mut scene, bounds(0, 32), true);
    widgets
        .bind_managed(&scene, source, control(1, kind))
        .unwrap();
    let handle = widgets.control_handle(&scene, ControlId(1)).unwrap();
    let mut other = Scene::new(bounds(0, 120)).unwrap();
    let target = node(&mut other, bounds(0, 32), true);
    let mut second = Widgets::new(Theme::default()).unwrap();
    second
        .bind_managed(&other, target, control(1, kind))
        .unwrap();
    other.take_damage();
    assert!(
        second
            .perform_handle(&mut other, handle, ControlAction::SetEnabled(false))
            .is_err()
    );
    assert_eq!(other.take_damage(), None);
    assert!(second.state(ControlId(1)).unwrap().enabled);
    let mut replacement = Widgets::new(Theme::default()).unwrap();
    replacement
        .bind_managed(&scene, source, control(1, kind))
        .unwrap();
    scene.take_damage();
    assert!(
        replacement
            .perform_handle(&mut scene, handle, ControlAction::SetEnabled(false))
            .is_err()
    );
    assert!(replacement.state(ControlId(1)).unwrap().enabled);
    assert!(scene.take_damage().is_none());
    widgets
        .perform_handle(&mut scene, handle, ControlAction::SetEnabled(false))
        .unwrap();
    assert!(widgets.focus_widget(&mut scene, Some(source)).is_err());
    assert_eq!(scene.focus(), None);
    scene.remove(source).unwrap();
    assert!(
        widgets
            .perform_handle(&mut scene, handle, ControlAction::SetEnabled(true))
            .is_err()
    );
}

#[test]
fn release_after_capture_was_revoked_does_not_activate_a_button() {
    let mut scene = Scene::new(bounds(0, 120)).unwrap();
    let button = node(&mut scene, bounds(0, 45), true);
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    widgets
        .bind(
            &scene,
            button,
            control(
                1,
                ControlKind::Button(crate::controls::ButtonStyle::Secondary),
            ),
        )
        .unwrap();
    let mut input = InputState::default();
    route(
        &mut widgets,
        &mut scene,
        &mut input,
        Input::WindowFocused { focused: true },
    );
    route(&mut widgets, &mut scene, &mut input, moved(12));
    for restore_capture in [false, true] {
        route(&mut widgets, &mut scene, &mut input, mouse(Phase::Pressed));
        assert_eq!(scene.capture_owner(), Some(button));
        scene.set_visible(button, false).unwrap();
        scene.set_visible(button, true).unwrap();
        if restore_capture {
            scene.set_capture(Some(button)).unwrap();
        }
        assert_eq!(
            route(&mut widgets, &mut scene, &mut input, mouse(Phase::Released)),
            None
        );
    }
    route(&mut widgets, &mut scene, &mut input, mouse(Phase::Pressed));
    assert_eq!(
        route(&mut widgets, &mut scene, &mut input, mouse(Phase::Released))
            .unwrap()
            .change,
        ControlChange::Activated
    );
}

#[test]
fn clear_choice_checks_the_scene_before_mutating_the_group() {
    use crate::controls::RadioGroup;
    let mut owner = Scene::new(bounds(0, 120)).unwrap();
    let mut foreign = Scene::new(bounds(0, 120)).unwrap();
    let group = RadioGroup(2);
    let kind = ControlKind::Tab {
        group,
        selected: true,
    };
    let active = node(&mut owner, bounds(10, 50), true);
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    widgets.bind(&owner, active, control(1, kind)).unwrap();
    owner.take_damage();
    foreign.take_damage();
    assert_eq!(widgets.clear_choice(&mut foreign, group), None);
    assert_eq!(widgets.state(ControlId(1)).unwrap().kind, kind);
    assert_eq!(foreign.take_damage(), None);
    assert_eq!(owner.take_damage(), None);
    assert_eq!(widgets.clear_choice(&mut owner, group), Some(ControlId(1)));
    assert_eq!(owner.take_damage(), Some(bounds(10, 50)));
}

#[test]
fn rejected_control_binding_does_not_shift_later_node_slots() {
    let mut scene = Scene::new(bounds(0, 120)).unwrap();
    let first = node(&mut scene, bounds(0, 30), true);
    let second = node(&mut scene, bounds(70, 100), true);
    let kind = ControlKind::Toggle { checked: false };
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    widgets
        .bind(&scene, first, control(u32::MAX, kind))
        .unwrap();
    assert!(matches!(
        widgets.bind(&scene, second, control(u32::MAX, kind)),
        Err(WidgetError::Control(ControlError::Duplicate { .. }))
    ));
    widgets.bind(&scene, second, control(0, kind)).unwrap();
    let event = widgets
        .perform(&mut scene, ControlId(0), ControlAction::Activate)
        .unwrap();
    assert_eq!(event.node, second);
    assert_eq!(event.change, ControlChange::Checked(true));
    assert_eq!(widgets.control_node(ControlId(u32::MAX)), Some(first));
}

#[test]
fn spinner_tick_only_wakes_for_visible_spinners_and_never_catches_up() {
    use std::time::{Duration, Instant};
    let mut scene = Scene::new(bounds(0, 120)).unwrap();
    let item = node(&mut scene, bounds(0, 50), false);
    let hidden = node(&mut scene, bounds(70, 120), false);
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    for node in [item, hidden] {
        widgets
            .bind(
                &scene,
                node,
                Widget::Spinner {
                    label: "Loading".into(),
                },
            )
            .unwrap();
    }
    scene.set_visible(hidden, false).unwrap();
    scene.take_damage();
    let now = Instant::now();
    let (due, changed) = widgets.animate_spinners(&mut scene, now, true).unwrap();
    assert!(!changed);
    assert_eq!(scene.take_damage(), None);
    let later = due + Duration::from_secs(30);
    let (next, changed) = widgets.animate_spinners(&mut scene, later, true).unwrap();
    assert!(changed);
    assert!(next > later);
    assert_eq!(widgets.spinner_step, 1);
    assert_eq!(scene.take_damage(), Some(bounds(0, 50)));
    assert_eq!(widgets.animate_spinners(&mut scene, next, false), None);
    scene.set_visible(item, false).unwrap();
    scene.take_damage();
    assert_eq!(widgets.animate_spinners(&mut scene, next, true), None);
    assert_eq!(scene.take_damage(), None);
    scene.set_visible(item, true).unwrap();
    assert_eq!(
        widgets
            .animate_spinners(&mut scene, next, true)
            .map(|(_, changed)| changed),
        Some(false)
    );
}

#[test]
fn group_arrows_skip_disabled_and_hidden_members_without_changing_variant() {
    use crate::controls::RadioGroup;
    let mut scene = Scene::new(bounds(0, 160)).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let group = RadioGroup(1);
    let ids: Vec<_> = (0..5)
        .map(|i| {
            let item = node(&mut scene, bounds(i * 30, (i + 1) * 30), true);
            let id = i as u32 + 1;
            let kind = match i {
                0 => ControlKind::Segment {
                    group,
                    selected: true,
                },
                1 | 2 => ControlKind::Segment {
                    group,
                    selected: false,
                },
                3 => ControlKind::Radio {
                    group: RadioGroup(2),
                    selected: false,
                },
                _ => ControlKind::Radio {
                    group,
                    selected: false,
                },
            };
            widgets.bind(&scene, item, control(id, kind)).unwrap();
            item
        })
        .collect();
    widgets
        .perform(&mut scene, ControlId(2), ControlAction::SetEnabled(false))
        .unwrap();
    scene.set_visible(ids[2], false).unwrap();
    let mut input = InputState::default();
    route(
        &mut widgets,
        &mut scene,
        &mut input,
        Input::WindowFocused { focused: true },
    );
    scene.set_focus(Some(ids[0])).unwrap();
    for (key, selected, previous) in [(Key::Right, 5, 1), (Key::Left, 1, 5)] {
        let event = route(
            &mut widgets,
            &mut scene,
            &mut input,
            Input::Key {
                key,
                phase: Phase::Pressed,
            },
        )
        .unwrap();
        assert_eq!(event.control, ControlId(selected));
        assert_eq!(
            event.change,
            ControlChange::Selected {
                previous: Some(ControlId(previous))
            }
        );
        assert_eq!(scene.focus(), Some(ids[selected as usize - 1]));
        assert!(matches!(
            widgets.state(ControlId(1)).unwrap().kind,
            ControlKind::Segment { .. }
        ));
    }
}

#[test]
fn stepper_arms_one_end_and_shares_typed_pointer_keyboard_actions() {
    let area = bounds(0, 120);
    let mut scene = Scene::new(area).unwrap();
    let item = node(&mut scene, area, true);
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    widgets
        .bind(
            &scene,
            item,
            control(
                1,
                ControlKind::Stepper(SteppedValue {
                    min: 0,
                    max: 20,
                    step: 10,
                    value: 10,
                }),
            ),
        )
        .unwrap();
    let mut input = InputState::default();
    let mut event = |e| route(&mut widgets, &mut scene, &mut input, e);
    event(Input::WindowFocused { focused: true });
    event(moved(112));
    event(mouse(Phase::Pressed));
    event(moved(6));
    assert_eq!(event(mouse(Phase::Released)), None);
    for x in [60, 112] {
        event(moved(x));
        assert_eq!(event(mouse(Phase::Pressed)), None);
        assert_eq!(
            event(mouse(Phase::Released)).map(|e| e.change),
            if x == 60 {
                None
            } else {
                Some(ControlChange::Value(20))
            }
        );
    }
    event(mouse(Phase::Pressed));
    assert_eq!(event(mouse(Phase::Released)), None);
    assert_eq!(
        event(Input::Key {
            key: Key::Left,
            phase: Phase::Pressed
        })
        .unwrap()
        .change,
        ControlChange::Value(10)
    );
}

#[test]
fn progress_update_validates_before_mutating_or_invalidating() {
    let area = bounds(0, 120);
    let mut scene = Scene::new(area).unwrap();
    let item = node(&mut scene, area, false);
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let label = "Progress".to_owned();
    let invalid = Progress {
        completed: 1,
        total: 0,
    };
    assert!(matches!(
        widgets.bind(
            &scene,
            item,
            Widget::Progress {
                label: label.clone(),
                value: invalid
            }
        ),
        Err(WidgetError::InvalidProgress)
    ));
    let start = Progress {
        completed: 0,
        total: 10,
    };
    widgets
        .bind(
            &scene,
            item,
            Widget::Progress {
                label,
                value: start,
            },
        )
        .unwrap();
    scene.take_damage();
    assert!(matches!(
        widgets.set_progress(&mut scene, item, invalid),
        Err(WidgetError::InvalidProgress)
    ));
    widgets.set_progress(&mut scene, item, start).unwrap();
    assert_eq!(scene.take_damage(), None);
    widgets
        .set_progress(
            &mut scene,
            item,
            Progress {
                completed: 7,
                ..start
            },
        )
        .unwrap();
    assert_eq!(scene.take_damage(), Some(area));
}

#[test]
fn capture_does_not_activate_when_the_release_is_outside() {
    let mut scene = Scene::new(bounds(0, 32)).unwrap();
    let item = node(&mut scene, bounds(0, 16), true);
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    widgets
        .bind(
            &scene,
            item,
            control(1, ControlKind::Check { checked: false }),
        )
        .unwrap();
    let mut input = InputState::default();
    route(
        &mut widgets,
        &mut scene,
        &mut input,
        Input::WindowFocused { focused: true },
    );
    route(&mut widgets, &mut scene, &mut input, moved(4));
    route(&mut widgets, &mut scene, &mut input, mouse(Phase::Pressed));
    route(&mut widgets, &mut scene, &mut input, moved(26));
    assert_eq!(
        route(&mut widgets, &mut scene, &mut input, mouse(Phase::Released)),
        None
    );
    let _ = scene.take_damage();
    route(&mut widgets, &mut scene, &mut input, moved(4));
    route(&mut widgets, &mut scene, &mut input, mouse(Phase::Pressed));
    let event = route(&mut widgets, &mut scene, &mut input, mouse(Phase::Released)).unwrap();
    assert_eq!(event.change, ControlChange::Checked(true));
    assert_eq!(scene.take_damage(), Some(bounds(0, 16)));
}

#[test]
fn changing_radio_invalidates_both_ends_and_slider_handles_wide_values() {
    let mut scene = Scene::new(bounds(0, 64)).unwrap();
    let first = node(&mut scene, bounds(0, 10), true);
    let second = node(&mut scene, bounds(20, 30), true);
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let group = crate::controls::RadioGroup(1);
    widgets
        .bind(
            &scene,
            first,
            control(
                1,
                ControlKind::Radio {
                    group,
                    selected: true,
                },
            ),
        )
        .unwrap();
    widgets
        .bind(
            &scene,
            second,
            control(
                2,
                ControlKind::Radio {
                    group,
                    selected: false,
                },
            ),
        )
        .unwrap();
    let _ = scene.take_damage();
    assert_eq!(
        widgets
            .perform(&mut scene, ControlId(2), ControlAction::Activate)
            .unwrap()
            .change,
        ControlChange::Selected {
            previous: Some(ControlId(1))
        }
    );
    assert_eq!(scene.take_damage(), Some(bounds(0, 30)));
    let slider = SteppedValue {
        min: i32::MIN,
        max: i32::MAX,
        value: 0,
        step: 1,
    };
    let area = bounds(i32::MIN, i32::MAX);
    assert_eq!(slider_value_at(slider, area, i32::MAX), i32::MAX);
    assert_eq!(slider_value_at(slider, area, i32::MIN), i32::MIN);
}

#[test]
fn image_draw_uses_layout_even_when_an_ancestor_clips_it() {
    let extent = ExtentPx {
        width: 4,
        height: 1,
    };
    let red = Pixel::from_straight(color(255, 0, 0));
    let blue = Pixel::from_straight(color(0, 0, 255));
    let image = Image::new(
        ExtentPx {
            width: 2,
            height: 1,
        },
        vec![red, blue],
    )
    .unwrap();
    let mut scene = Scene::new(RectPx {
        bottom: 1,
        ..bounds(0, 4)
    })
    .unwrap();
    let parent = node(&mut scene, bounds(2, 4), false);
    let child = scene
        .insert(NodeSpec {
            parent: Some(parent),
            bounds: bounds(0, 4),
            fill: color(0, 0, 0),
            visible: true,
            hit_testable: false,
            focusable: false,
        })
        .unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    widgets.bind(&scene, child, Widget::Image(image)).unwrap();
    let item = scene
        .paint_commands()
        .find(|item| item.node == child)
        .unwrap();
    let mut pixels = [Pixel::TRANSPARENT; 4];
    widgets
        .paint(
            item,
            item.bounds,
            1.0,
            &mut Canvas::new(&mut pixels, extent, 4).unwrap(),
            &mut TextPainter::new(),
            (false, None),
        )
        .unwrap();
    assert_eq!(pixels, [Pixel::TRANSPARENT, Pixel::TRANSPARENT, blue, blue]);
}
