use super::*;
use crate::input::{Input, InputState, Phase, PointerButton};

fn date(month: u8, day: u8) -> CivilDate {
    CivilDate::new(CivilMonth::new(2024, month).unwrap(), day).unwrap()
}

fn scene_and_widgets() -> (Scene, Widgets) {
    let scene = Scene::new(RectPx {
        left: 0,
        top: 0,
        right: 460,
        bottom: 380,
    })
    .unwrap();
    (scene, Widgets::new(Theme::default()).unwrap())
}

fn calendar(widgets: &Widgets, picker: Picker) -> &Date {
    widgets
        .pickers
        .get(&picker.node)
        .unwrap()
        .model
        .calendar()
        .unwrap()
}

fn day_node(widgets: &Widgets, picker: Picker, date: CivilDate) -> NodeId {
    let calendar = calendar(widgets, picker);
    let index = calendar
        .shown
        .cells(calendar.week_start)
        .iter()
        .position(|&cell| cell == Some(date))
        .unwrap();
    calendar.days[index].node
}

fn layout(scene: &mut Scene, widgets: &mut Widgets, picker: Picker) {
    scene
        .set_bounds(
            picker.node,
            RectPx {
                left: 10,
                top: 10,
                right: 10 + picker.preferred.width as i32,
                bottom: 10 + picker.preferred.height as i32,
            },
        )
        .unwrap();
    widgets.reflow_pickers(scene, None, 1.).unwrap();
}

fn input(
    scene: &mut Scene,
    widgets: &mut Widgets,
    state: &mut InputState,
    event: Input,
) -> Option<WidgetMessage> {
    let route = state.apply_filtered(scene, event, |scene, node| {
        widgets.accepts_input_owner(scene, node)
    });
    widgets
        .dispatch(scene, event, route, state.pointer(), 1.)
        .unwrap()
}

fn move_pointer(scene: &mut Scene, widgets: &mut Widgets, state: &mut InputState, node: NodeId) {
    let bounds = scene.widget_bounds(node).unwrap();
    assert_eq!(
        input(
            scene,
            widgets,
            state,
            Input::PointerMoved {
                position: PointPx {
                    x: i32::midpoint(bounds.left, bounds.right),
                    y: i32::midpoint(bounds.top, bounds.bottom),
                },
            }
        ),
        None
    );
}

fn click(
    scene: &mut Scene,
    widgets: &mut Widgets,
    state: &mut InputState,
    node: NodeId,
) -> Option<WidgetMessage> {
    move_pointer(scene, widgets, state, node);
    assert_eq!(primary(scene, widgets, state, Phase::Pressed), None);
    primary(scene, widgets, state, Phase::Released)
}

fn key(
    scene: &mut Scene,
    widgets: &mut Widgets,
    state: &mut InputState,
    key: Key,
) -> Option<WidgetMessage> {
    assert_eq!(
        input(
            scene,
            widgets,
            state,
            Input::Key {
                key,
                phase: Phase::Pressed
            }
        ),
        None
    );
    input(
        scene,
        widgets,
        state,
        Input::Key {
            key,
            phase: Phase::Released,
        },
    )
}

#[test]
fn calendar_range_pointer_previews_then_commits_reversed_and_same_day_endpoints() {
    let (mut scene, mut widgets) = scene_and_widgets();
    let spec = PickerSpec::CalendarRange {
        value: None,
        initial_month: date(2, 1).month(),
        min: Some(date(2, 10)),
        max: Some(date(2, 20)),
        disabled_dates: &[date(2, 13)],
        disabled_weekdays: &[Weekday::Wednesday],
        week_start: Weekday::Sunday,
    };
    let picker = widgets.mount_picker(&mut scene, None, spec).unwrap();
    assert!(matches!(
        widgets.mount_picker_popup(&mut scene, None, "Range", spec),
        Err(WidgetError::InvalidPicker)
    ));
    layout(&mut scene, &mut widgets, picker);
    let node = |widgets: &Widgets, d| day_node(widgets, picker, date(2, d));
    for disabled in [9, 13, 14, 21] {
        assert!(widgets.enabled(node(&widgets, disabled)).is_none());
    }
    assert!(
        calendar(&widgets, picker)
            .navigation
            .iter()
            .all(|cell| widgets.enabled(cell.node).is_none())
    );
    let mut state = InputState::default();
    input(
        &mut scene,
        &mut widgets,
        &mut state,
        Input::WindowFocused { focused: true },
    );
    let first = node(&widgets, 16);
    let last = node(&widgets, 12);
    let disabled = node(&widgets, 13);
    let middle = node(&widgets, 15);
    assert_eq!(click(&mut scene, &mut widgets, &mut state, first), None);
    assert!(!widgets.picker_range_day(middle));
    assert_eq!(click(&mut scene, &mut widgets, &mut state, disabled), None);
    assert_eq!(
        widgets.picker_value(&scene, picker.node),
        Some(PickerValue::CalendarRange(None))
    );
    move_pointer(&mut scene, &mut widgets, &mut state, last);
    assert!(widgets.picker_range_day(middle));
    input(&mut scene, &mut widgets, &mut state, Input::PointerLeft);
    assert!(!widgets.picker_range_day(middle));
    let span = DateSpan {
        start: date(2, 12),
        end: date(2, 16),
    };
    assert_eq!(
        click(&mut scene, &mut widgets, &mut state, last),
        Some(WidgetMessage::PickerChanged {
            node: picker.node,
            change: PickerChange::CalendarRange(span),
        })
    );
    assert_eq!(
        widgets.picker_value(&scene, picker.node),
        Some(PickerValue::CalendarRange(Some(span)))
    );
    assert!(widgets.picker_range_day(middle));
    assert_eq!(click(&mut scene, &mut widgets, &mut state, last), None);
    let single = DateSpan {
        start: span.start,
        end: span.start,
    };
    assert_eq!(
        click(&mut scene, &mut widgets, &mut state, last),
        Some(WidgetMessage::PickerChanged {
            node: picker.node,
            change: PickerChange::CalendarRange(single),
        })
    );
    assert_eq!(click(&mut scene, &mut widgets, &mut state, last), None);
    assert_eq!(click(&mut scene, &mut widgets, &mut state, last), None);
}

#[test]
fn calendar_range_keyboard_moves_across_months_and_escape_preserves_committed_range() {
    let (mut scene, mut widgets) = scene_and_widgets();
    let saved = DateSpan {
        start: date(2, 27),
        end: date(2, 28),
    };
    let picker = widgets
        .mount_picker(
            &mut scene,
            None,
            PickerSpec::CalendarRange {
                value: Some(saved),
                initial_month: date(3, 1).month(),
                min: None,
                max: None,
                disabled_dates: &[date(3, 1)],
                disabled_weekdays: &[],
                week_start: Weekday::Monday,
            },
        )
        .unwrap();
    layout(&mut scene, &mut widgets, picker);
    let first = day_node(&widgets, picker, date(2, 29));
    widgets.focus_widget(&mut scene, Some(first)).unwrap();
    let mut state = InputState::default();
    input(
        &mut scene,
        &mut widgets,
        &mut state,
        Input::WindowFocused { focused: true },
    );
    assert_eq!(key(&mut scene, &mut widgets, &mut state, Key::Space), None);
    assert_eq!(key(&mut scene, &mut widgets, &mut state, Key::Right), None);
    let end = day_node(&widgets, picker, date(3, 2));
    assert_eq!(scene.focus(), Some(end));
    assert!(widgets.picker_range_day(end));
    assert_eq!(
        widgets.picker_value(&scene, picker.node),
        Some(PickerValue::CalendarRange(Some(saved)))
    );
    assert_eq!(key(&mut scene, &mut widgets, &mut state, Key::Escape), None);
    assert!(!widgets.picker_range_day(end));
    assert_eq!(key(&mut scene, &mut widgets, &mut state, Key::Enter), None);
    assert_eq!(key(&mut scene, &mut widgets, &mut state, Key::Left), None);
    assert_eq!(scene.focus(), Some(first));
    assert_eq!(
        key(&mut scene, &mut widgets, &mut state, Key::Enter),
        Some(WidgetMessage::PickerChanged {
            node: picker.node,
            change: PickerChange::CalendarRange(DateSpan {
                start: date(2, 29),
                end: date(3, 2)
            }),
        })
    );
}

#[test]
fn calendar_range_month_navigation_does_not_release_onto_a_recycled_day() {
    let (mut scene, mut widgets, picker, mut state) = march_calendar();
    let first = day_node(&widgets, picker, date(3, 2));
    assert_eq!(click(&mut scene, &mut widgets, &mut state, first), None);

    let held = day_node(&widgets, picker, date(3, 1));
    move_pointer(&mut scene, &mut widgets, &mut state, held);
    assert_eq!(
        primary(&mut scene, &mut widgets, &mut state, Phase::Pressed),
        None
    );
    assert_eq!(scene.capture_owner(), Some(held));
    assert_eq!(key(&mut scene, &mut widgets, &mut state, Key::Left), None);
    assert_eq!(scene.focus(), Some(day_node(&widgets, picker, date(2, 29))));
    assert_eq!(day_node(&widgets, picker, date(2, 2)), held);
    assert_eq!(scene.capture_owner(), None);

    assert_eq!(
        primary(&mut scene, &mut widgets, &mut state, Phase::Released),
        None
    );
    assert_eq!(
        widgets.picker_value(&scene, picker.node),
        Some(PickerValue::CalendarRange(None))
    );
    assert_eq!(
        key(&mut scene, &mut widgets, &mut state, Key::Enter),
        Some(WidgetMessage::PickerChanged {
            node: picker.node,
            change: PickerChange::CalendarRange(DateSpan {
                start: date(2, 29),
                end: date(3, 2)
            }),
        })
    );
}

#[test]
fn calendar_range_programmatic_month_reset_cancels_held_day_input() {
    let (mut scene, mut widgets, picker, mut state) = march_calendar();
    let held = day_node(&widgets, picker, date(3, 1));
    move_pointer(&mut scene, &mut widgets, &mut state, held);
    assert_eq!(
        primary(&mut scene, &mut widgets, &mut state, Phase::Pressed),
        None
    );
    assert_eq!(
        input(
            &mut scene,
            &mut widgets,
            &mut state,
            Input::Key {
                key: Key::Space,
                phase: Phase::Pressed
            }
        ),
        None
    );
    let focus_version = scene.focus_version();

    let saved = DateSpan {
        start: date(2, 10),
        end: date(2, 12),
    };
    widgets
        .set_picker_value(
            &mut scene,
            picker.node,
            PickerValue::CalendarRange(Some(saved)),
        )
        .unwrap();
    assert_eq!(day_node(&widgets, picker, date(2, 2)), held);
    assert_eq!(scene.focus(), Some(held));
    assert_eq!(scene.focus_version(), focus_version);
    assert_eq!(
        primary(&mut scene, &mut widgets, &mut state, Phase::Released),
        None
    );
    assert_eq!(
        input(
            &mut scene,
            &mut widgets,
            &mut state,
            Input::Key {
                key: Key::Space,
                phase: Phase::Released
            }
        ),
        None
    );
    assert!(!widgets.picker_range_day(held));
    assert_eq!(
        widgets.picker_value(&scene, picker.node),
        Some(PickerValue::CalendarRange(Some(saved)))
    );

    // A fresh activation starts a new range; neither stale release started it.
    assert_eq!(key(&mut scene, &mut widgets, &mut state, Key::Space), None);
    assert!(widgets.picker_range_day(held));
}

fn march_calendar() -> (Scene, Widgets, Picker, InputState) {
    let (mut scene, mut widgets) = scene_and_widgets();
    let picker = widgets
        .mount_picker(
            &mut scene,
            None,
            PickerSpec::CalendarRange {
                value: None,
                initial_month: date(3, 1).month(),
                min: None,
                max: None,
                disabled_dates: &[],
                disabled_weekdays: &[],
                week_start: Weekday::Monday,
            },
        )
        .unwrap();
    layout(&mut scene, &mut widgets, picker);
    let mut state = InputState::default();
    input(
        &mut scene,
        &mut widgets,
        &mut state,
        Input::WindowFocused { focused: true },
    );
    (scene, widgets, picker, state)
}

fn primary(
    scene: &mut Scene,
    widgets: &mut Widgets,
    state: &mut InputState,
    phase: Phase,
) -> Option<WidgetMessage> {
    input(
        scene,
        widgets,
        state,
        Input::PointerButton {
            button: PointerButton::Primary,
            phase,
        },
    )
}

#[test]
fn calendar_range_validates_initial_and_programmatic_ranges_and_can_clear() {
    let (mut scene, mut widgets) = scene_and_widgets();
    let spec = |value, min| PickerSpec::CalendarRange {
        value,
        initial_month: date(1, 1).month(),
        min: Some(min),
        max: Some(date(3, 1)),
        disabled_dates: &[],
        disabled_weekdays: &[Weekday::Thursday],
        week_start: Weekday::Sunday,
    };
    let invalid = DateSpan {
        start: date(2, 28),
        end: date(2, 29),
    };
    for spec in [spec(Some(invalid), date(2, 1)), spec(None, date(3, 2))] {
        assert!(matches!(
            widgets.mount_picker(&mut scene, None, spec),
            Err(WidgetError::InvalidPicker)
        ));
    }
    let picker = widgets
        .mount_picker(&mut scene, None, spec(None, date(2, 1)))
        .unwrap();
    assert_eq!(calendar(&widgets, picker).shown, date(2, 1).month());
    let valid = DateSpan {
        start: date(2, 28),
        end: date(3, 1),
    };
    widgets
        .set_picker_value(
            &mut scene,
            picker.node,
            PickerValue::CalendarRange(Some(valid)),
        )
        .unwrap();
    for rejected in [
        invalid,
        DateSpan {
            start: valid.end,
            end: valid.start,
        },
    ] {
        assert!(matches!(
            widgets.set_picker_value(
                &mut scene,
                picker.node,
                PickerValue::CalendarRange(Some(rejected))
            ),
            Err(WidgetError::InvalidPicker)
        ));
        assert_eq!(
            widgets.picker_value(&scene, picker.node),
            Some(PickerValue::CalendarRange(Some(valid)))
        );
    }
    widgets
        .set_picker_value(&mut scene, picker.node, PickerValue::CalendarRange(None))
        .unwrap();
    assert_eq!(
        widgets.picker_value(&scene, picker.node),
        Some(PickerValue::CalendarRange(None))
    );
    assert_eq!(calendar(&widgets, picker).shown, date(2, 1).month());
}

#[test]
fn calendar_range_arrow_keeps_focus_when_destination_is_fully_clipped() {
    for (from, direction, clip_above) in [(1, Key::Down, false), (31, Key::Right, true)] {
        let (mut scene, mut widgets, picker, mut state) = march_calendar();
        let focused = day_node(&widgets, picker, date(3, from));
        let bounds = scene.widget_bounds(focused).unwrap();
        let mut clip = scene.widget_viewport();
        if clip_above {
            // April 1 would be in the first row; March 31's slot would also be hidden.
            clip.top = bounds.top;
        } else {
            clip.bottom = bounds.bottom;
        }
        scene.set_viewport(clip).unwrap();
        widgets.focus_widget(&mut scene, Some(focused)).unwrap();
        assert_eq!(key(&mut scene, &mut widgets, &mut state, Key::Space), None);
        assert_eq!(key(&mut scene, &mut widgets, &mut state, direction), None);
        assert_eq!(scene.focus(), Some(focused));
        assert_eq!(calendar(&widgets, picker).shown, date(3, 1).month());
        assert_eq!(
            key(&mut scene, &mut widgets, &mut state, Key::Space),
            Some(WidgetMessage::PickerChanged {
                node: picker.node,
                change: PickerChange::CalendarRange(DateSpan {
                    start: date(3, from),
                    end: date(3, from),
                }),
            })
        );
    }
}

#[test]
fn calendar_range_escape_cancels_held_day_release() {
    let (mut scene, mut widgets, picker, mut state) = march_calendar();
    let first = day_node(&widgets, picker, date(3, 1));
    let held = day_node(&widgets, picker, date(3, 2));
    assert_eq!(click(&mut scene, &mut widgets, &mut state, first), None);
    move_pointer(&mut scene, &mut widgets, &mut state, held);
    assert!(widgets.picker_range_day(held));
    assert_eq!(
        primary(&mut scene, &mut widgets, &mut state, Phase::Pressed),
        None
    );
    assert_eq!(scene.capture_owner(), Some(held));
    assert_eq!(key(&mut scene, &mut widgets, &mut state, Key::Escape), None);
    assert_eq!(scene.capture_owner(), None);
    assert_eq!(
        primary(&mut scene, &mut widgets, &mut state, Phase::Released),
        None
    );
    assert!(!widgets.picker_range_day(held));
    assert_eq!(click(&mut scene, &mut widgets, &mut state, first), None);
    assert_eq!(
        click(&mut scene, &mut widgets, &mut state, first),
        Some(WidgetMessage::PickerChanged {
            node: picker.node,
            change: PickerChange::CalendarRange(DateSpan {
                start: date(3, 1),
                end: date(3, 1),
            }),
        })
    );
}

#[cfg(feature = "accessibility")]
#[test]
fn calendar_range_ax_click_does_not_follow_recycled_day_identity() {
    use accesskit::{Action, ActionRequest, NodeId as AxId, TreeId};

    let (mut scene, mut widgets, picker, mut state) = march_calendar();
    let day = day_node(&widgets, picker, date(3, 1));
    let root = AxId(picker.node.a11y_number());
    let click_request = |target_node| ActionRequest {
        action: Action::Click,
        target_tree: TreeId::ROOT,
        target_node,
        data: None,
    };
    let march = {
        widgets.focus_widget(&mut scene, Some(day)).unwrap();
        let viewport = scene.widget_viewport();
        widgets
            .ax_project(&mut scene, "Calendar", viewport, 1.)
            .focus
    };
    let [prev, next] = calendar(&widgets, picker).navigation;
    assert_eq!(click(&mut scene, &mut widgets, &mut state, prev.node), None);
    assert_eq!(day_node(&widgets, picker, date(2, 2)), day);

    widgets.focus_widget(&mut scene, Some(day)).unwrap();
    let viewport = scene.widget_viewport();
    let february_tree = widgets.ax_project(&mut scene, "Calendar", viewport, 1.);
    let february = february_tree.focus;
    assert_ne!(march, february);
    let calendar_children = february_tree
        .nodes
        .iter()
        .find(|(id, _)| *id == root)
        .unwrap()
        .1
        .children();
    assert!(calendar_children.contains(&february));
    assert!(!calendar_children.contains(&march));
    assert_eq!(
        widgets.ax_action(&mut scene, click_request(march), 1.),
        None
    );
    assert!(!widgets.picker_range_day(day));
    assert_eq!(
        widgets.ax_action(&mut scene, click_request(february), 1.),
        None
    );
    assert!(widgets.picker_range_day(day));
    assert_eq!(key(&mut scene, &mut widgets, &mut state, Key::Escape), None);

    assert_eq!(
        widgets.ax_action(&mut scene, click_request(AxId(next.node.a11y_number())), 1.),
        None
    );
    assert_eq!(day_node(&widgets, picker, date(3, 1)), day);
    widgets.focus_widget(&mut scene, Some(day)).unwrap();
    let march_again = widgets
        .ax_project(&mut scene, "Calendar", viewport, 1.)
        .focus;
    assert_ne!(march_again, march);
    assert_ne!(march_again, february);
    for retired in [march, february] {
        assert_eq!(
            widgets.ax_action(&mut scene, click_request(retired), 1.),
            None
        );
        assert!(!widgets.picker_range_day(day));
    }
    assert_eq!(
        widgets.ax_action(&mut scene, click_request(march_again), 1.),
        None
    );
    assert!(widgets.picker_range_day(day));
}

#[cfg(feature = "accessibility")]
#[test]
fn calendar_range_ax_reports_both_committed_dates_and_ignores_preview() {
    use accesskit::{NodeId as AxId, Role};

    let (mut scene, mut widgets, picker, mut state) = march_calendar();
    let viewport = scene.widget_viewport();
    let value = |scene: &mut Scene, widgets: &Widgets| {
        let tree = widgets.ax_project(scene, "Calendar", viewport, 1.);
        let node = &tree
            .nodes
            .iter()
            .find(|(id, _)| *id == AxId(picker.node.a11y_number()))
            .unwrap()
            .1;
        assert_eq!(node.role(), Role::Group);
        node.value().unwrap().to_owned()
    };
    for (end, expected) in [
        (date(3, 1), "2024-02-29 – 2024-03-01"),
        (date(4, 2), "2024-02-29 – 2024-04-02"),
    ] {
        widgets
            .set_picker_value(
                &mut scene,
                picker.node,
                PickerValue::CalendarRange(Some(DateSpan {
                    start: date(2, 29),
                    end,
                })),
            )
            .unwrap();
        assert_eq!(value(&mut scene, &widgets), expected);
        let preview = day_node(&widgets, picker, date(2, 26));
        assert_eq!(click(&mut scene, &mut widgets, &mut state, preview), None);
        assert!(widgets.picker_range_day(preview));
        assert_eq!(value(&mut scene, &widgets), expected);
    }

    // A visible calendar group still needs an AX update when only its clipped days change.
    let header = calendar(&widgets, picker).header;
    let header_bounds = scene.widget_bounds(header).unwrap();
    scene
        .set_viewport(RectPx {
            bottom: header_bounds.bottom,
            ..viewport
        })
        .unwrap();
    scene.take_damage();
    widgets
        .set_picker_value(
            &mut scene,
            picker.node,
            PickerValue::CalendarRange(Some(DateSpan {
                start: date(2, 29),
                end: date(4, 3),
            })),
        )
        .unwrap();
    assert!(scene.has_damage());
    assert_eq!(value(&mut scene, &widgets), "2024-02-29 – 2024-04-03");
}
