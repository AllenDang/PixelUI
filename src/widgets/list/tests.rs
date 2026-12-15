use super::*;

fn interactive_list(mode: ListSelectionMode) -> (Scene, Widgets, NodeId, crate::input::InputState) {
    let bounds = RectPx {
        left: 0,
        top: 0,
        right: 180,
        bottom: 32,
    };
    let mut scene = Scene::new(bounds).unwrap();
    let id = scene
        .insert(crate::scene::NodeSpec {
            parent: None,
            bounds,
            visible: true,
            hit_testable: true,
            focusable: true,
            fill: color(0, 0, 0),
        })
        .unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let rows = (1..=10)
        .map(|id| ListRow::item(RowKey(id), id.to_string()))
        .collect();
    widgets
        .bind_managed(
            &scene,
            id,
            Widget::List(List::from_rows(16, rows).unwrap().with_selection_mode(mode)),
        )
        .unwrap();
    let mut input = crate::input::InputState::default();
    input.apply(&mut scene, Input::WindowFocused { focused: true });
    scene.set_focus(Some(id)).unwrap();
    (scene, widgets, id, input)
}

fn send(
    scene: &mut Scene,
    widgets: &mut Widgets,
    input: &mut crate::input::InputState,
    event: Input,
) -> Option<WidgetMessage> {
    let route = input.apply(scene, event);
    widgets
        .dispatch(scene, event, route, input.pointer(), 1.)
        .unwrap()
}

#[test]
fn list_selection_change_never_retargets_an_armed_enter_or_space() {
    for (mode, key) in [
        (ListSelectionMode::Single, Key::Enter),
        (ListSelectionMode::Multiple, Key::Space),
    ] {
        let (mut scene, mut widgets, id, mut input) = interactive_list(mode);
        widgets
            .set_list_selection_keys(&mut scene, id, &[RowKey(1)])
            .unwrap();
        let press = Input::Key {
            key,
            phase: Phase::Pressed,
        };
        let release = Input::Key {
            key,
            phase: Phase::Released,
        };
        assert_eq!(send(&mut scene, &mut widgets, &mut input, press), None);
        widgets
            .set_list_selection_keys(&mut scene, id, &[RowKey(2)])
            .unwrap();
        assert_eq!(send(&mut scene, &mut widgets, &mut input, release), None);
        assert_eq!(widgets.list_selected_keys(id).unwrap(), [RowKey(2)]);
        assert_eq!(send(&mut scene, &mut widgets, &mut input, press), None);
        assert!(send(&mut scene, &mut widgets, &mut input, release).is_some());
    }
}

#[test]
fn changing_the_list_cursor_by_pointer_cannot_retarget_a_key_release() {
    for (mode, key) in [
        (ListSelectionMode::Single, Key::Enter),
        (ListSelectionMode::Multiple, Key::Space),
    ] {
        let (mut scene, mut widgets, id, mut input) = interactive_list(mode);
        widgets
            .set_list_selection_keys(&mut scene, id, &[RowKey(1)])
            .unwrap();
        let key_event = |phase| Input::Key { key, phase };
        send(
            &mut scene,
            &mut widgets,
            &mut input,
            key_event(Phase::Pressed),
        );
        send(
            &mut scene,
            &mut widgets,
            &mut input,
            Input::PointerMoved {
                position: PointPx { x: 8, y: 22 },
            },
        );
        send(
            &mut scene,
            &mut widgets,
            &mut input,
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Pressed,
            },
        );
        assert_eq!(scene.focus(), Some(id));
        assert_eq!(
            send(
                &mut scene,
                &mut widgets,
                &mut input,
                key_event(Phase::Released)
            ),
            None
        );
        assert_eq!(
            widgets.list_selected_keys(id).unwrap(),
            if mode == ListSelectionMode::Single {
                [RowKey(2)]
            } else {
                [RowKey(1)]
            }
        );
    }
}

#[test]
fn releasing_a_list_pointer_arm_cannot_retarget_a_key_armed_later() {
    let (mut scene, mut widgets, id, mut input) = interactive_list(ListSelectionMode::Multiple);
    let mut event = |event| send(&mut scene, &mut widgets, &mut input, event);
    let pointer = |phase| Input::PointerButton {
        button: PointerButton::Primary,
        phase,
    };
    let space = |phase| Input::Key {
        key: Key::Space,
        phase,
    };
    event(Input::PointerMoved {
        position: PointPx { x: 8, y: 8 },
    });
    event(pointer(Phase::Pressed));
    event(Input::Key {
        key: Key::Down,
        phase: Phase::Pressed,
    });
    event(space(Phase::Pressed));
    assert!(event(pointer(Phase::Released)).is_some());
    assert_eq!(event(space(Phase::Released)), None);
    assert_eq!(widgets.list_selected_keys(id).unwrap(), [RowKey(1)]);
}

#[test]
fn list_can_reveal_an_already_selected_key() {
    let (mut scene, mut widgets, id, mut input) = interactive_list(ListSelectionMode::Single);
    widgets
        .set_list_selection_keys(&mut scene, id, &[RowKey(1)])
        .unwrap();
    send(
        &mut scene,
        &mut widgets,
        &mut input,
        Input::PointerMoved {
            position: PointPx { x: 8, y: 8 },
        },
    );
    send(
        &mut scene,
        &mut widgets,
        &mut input,
        Input::Scroll {
            delta_x_px: 0,
            delta_y_px: 100,
        },
    );
    assert!(
        widgets
            .set_list_selection_keys(&mut scene, id, &[RowKey(1)])
            .unwrap()
    );
    assert!(
        !widgets
            .set_list_selection_keys(&mut scene, id, &[RowKey(1)])
            .unwrap()
    );
}

#[test]
fn list_pointer_release_cannot_resurrect_an_arm_after_reacquiring_capture() {
    let (mut scene, mut widgets, id, mut input) = interactive_list(ListSelectionMode::Single);
    send(
        &mut scene,
        &mut widgets,
        &mut input,
        Input::PointerMoved {
            position: PointPx { x: 8, y: 8 },
        },
    );
    let press = Input::PointerButton {
        button: PointerButton::Primary,
        phase: Phase::Pressed,
    };
    let release = Input::PointerButton {
        button: PointerButton::Primary,
        phase: Phase::Released,
    };
    send(&mut scene, &mut widgets, &mut input, press);
    scene.set_capture(None).unwrap();
    scene.set_capture(Some(id)).unwrap();
    assert_eq!(send(&mut scene, &mut widgets, &mut input, release), None);
    send(&mut scene, &mut widgets, &mut input, press);
    assert!(
        matches!(send(&mut scene, &mut widgets, &mut input, release), Some(WidgetMessage::ListActivated { node, .. }) if node == id)
    );
}

#[test]
fn keyed_refresh_keeps_selection_and_never_resurrects_a_removed_identity() {
    let bounds = RectPx {
        left: 0,
        top: 0,
        right: 160,
        bottom: 60,
    };
    let mut scene = Scene::new(bounds).unwrap();
    let node = scene
        .insert(crate::scene::NodeSpec {
            parent: None,
            bounds,
            visible: true,
            hit_testable: true,
            focusable: true,
            fill: Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            },
        })
        .unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    widgets
        .bind(
            &scene,
            node,
            Widget::List(
                List::from_rows(14, vec![])
                    .unwrap()
                    .with_selection_mode(ListSelectionMode::Multiple),
            ),
        )
        .unwrap();
    scene.set_focus(Some(node)).unwrap();
    let one = RowKey(300);
    let two = RowKey(100);
    let section = RowKey(900);
    let foreign = &mut Scene::new(bounds).unwrap();
    let rows = || {
        vec![
            ListRow::section(section, "最近"),
            ListRow::item(one, "你好"),
            ListRow::item(two, "世界"),
        ]
    };
    assert!(widgets.replace_list_rows(&mut scene, node, rows()).unwrap());
    assert!(!widgets.replace_list_rows(&mut scene, node, rows()).unwrap());
    assert!(
        widgets
            .set_list_selection_keys(&mut scene, node, &[two, one])
            .unwrap()
    );
    assert_eq!(widgets.list_selected_keys(node).unwrap(), [one, two]);
    let old = widgets.list_selection(node).unwrap();
    scene.take_damage();
    assert!(widgets.replace_list_rows(foreign, node, vec![]).is_err());
    assert!(
        widgets
            .replace_list_rows(
                &mut scene,
                node,
                vec![ListRow::item(one, "a"), ListRow::item(one, "b")]
            )
            .is_err()
    );
    assert!(
        widgets
            .replace_list_rows(
                &mut scene,
                node,
                vec![ListRow::item(one, "界".repeat(MAX_LABEL_BYTES))]
            )
            .is_err()
    );
    assert!(
        widgets
            .set_list_selection_keys(&mut scene, node, &[section])
            .is_err()
    );
    assert!(
        widgets
            .set_list_selection_keys(&mut scene, node, &[one, one])
            .is_err()
    );
    assert_eq!(scene.take_damage(), None);
    assert_eq!(widgets.list_selection(node).unwrap(), old);
    assert!(
        widgets
            .replace_list_rows(&mut scene, node, vec![ListRow::item(two, "更新")])
            .unwrap()
    );
    assert_eq!(widgets.list_selection(node).unwrap(), [old[1]]);
    assert_eq!(widgets.list_row_key(node, old[0]), None);
    assert_eq!(scene.focus(), Some(node));
    assert!(widgets.replace_list_rows(&mut scene, node, rows()).unwrap());
    assert_eq!(widgets.list_row_key(node, old[0]), None);
    assert!(
        widgets
            .set_list_selection_keys(&mut scene, node, &[one, two])
            .unwrap()
    );
    assert_ne!(widgets.list_selection(node).unwrap()[0], old[0]);
    assert!(matches!(
        widgets
            .move_list_row(&mut scene, node, two, Some(one))
            .unwrap(),
        Some(WidgetMessage::ListReordered { .. })
    ));
    assert_eq!(widgets.list_selected_keys(node).unwrap(), [two, one]);
}
