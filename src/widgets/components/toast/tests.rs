use super::*;
use crate::{controls::ControlSpec, input::InputState, scene::FocusDirection};

const VIEW: RectPx = RectPx {
    left: 0,
    top: 0,
    right: 640,
    bottom: 400,
};
const UNDO: ControlId = ControlId(91);
const SECOND: Duration = Duration::from_secs(1);

fn setup() -> (Widgets, Scene, Instant) {
    (
        Widgets::new(Theme::default()).unwrap(),
        Scene::new(VIEW).unwrap(),
        Instant::now(),
    )
}

fn add_button(widgets: &mut Widgets, scene: &mut Scene) -> NodeId {
    let node = insert(scene, None, TRANSPARENT, true, true, true).unwrap();
    scene
        .set_bounds(
            node,
            RectPx {
                right: 100,
                bottom: 40,
                ..VIEW
            },
        )
        .unwrap();
    widgets
        .bind_managed(
            scene,
            node,
            Widget::Control {
                id: UNDO,
                spec: ControlSpec {
                    kind: ControlKind::Button(Default::default()),
                    enabled: true,
                },
                label: "Undo command".into(),
                skin: None,
            },
        )
        .unwrap();
    node
}

fn send(
    widgets: &mut Widgets,
    scene: &mut Scene,
    input: &mut InputState,
    event: Input,
) -> Option<WidgetMessage> {
    let route = input.apply_with_hits(
        scene,
        event,
        |scene, node| widgets.accepts_input_owner(scene, node),
        |fill, point| widgets.custom_hit(fill, point, 1.),
    );
    widgets
        .dispatch(scene, event, route, input.pointer(), 1.)
        .unwrap()
}

fn key(key: Key, phase: Phase) -> Input {
    Input::Key { key, phase }
}

fn center(scene: &Scene, node: NodeId) -> PointPx {
    let clip = scene.widget_clip(node).unwrap();
    PointPx {
        x: (clip.left + clip.right) / 2,
        y: (clip.top + clip.bottom) / 2,
    }
}

#[test]
fn deadlines_expire_without_input_and_leave_no_retained_bindings() {
    let (mut widgets, mut scene, now) = setup();
    scene.take_damage();
    let id = widgets
        .show_toast_at(
            &mut scene,
            ToastSpec::new("Saved").description("All done"),
            now,
        )
        .unwrap();
    assert_eq!(scene.focus(), None);
    assert!(!scene.has_damage());
    assert_eq!(
        widgets.toast_tick(&mut scene, 1., now, true, false, None),
        (Some(now + DEFAULT_DURATION), true)
    );
    assert_eq!(scene.take_damage(), scene.widget_clip(id.0));
    assert_eq!(
        widgets.toast_tick(&mut scene, 1., now + SECOND, true, false, None),
        (Some(now + DEFAULT_DURATION), false)
    );
    assert_eq!(
        widgets.toast_tick(&mut scene, 1., now + DEFAULT_DURATION, true, false, None),
        (None, true)
    );
    assert!(scene.take_damage().is_some());
    assert_eq!(scene.paint_commands().len(), 0);
    assert_eq!(widgets.by_node.keys().count(), 0);
    assert_eq!(widgets.custom.keys().count(), 0);
    assert!(widgets.label_formats.is_empty());
    assert!(widgets.text_roles.is_empty());
    assert!(!widgets.close_toast(&mut scene, id));
    assert_eq!(
        widgets.toast_tick(&mut scene, 1., now + DEFAULT_DURATION, true, false, None),
        (None, false)
    );
}

#[test]
fn keyed_replacement_refreshes_content_lifetime_and_identity() {
    let (mut widgets, mut scene, now) = setup();
    let id = widgets
        .show_toast_at(
            &mut scene,
            ToastSpec::new("Uploading").key("upload").persistent(),
            now,
        )
        .unwrap();
    let later = now + 3 * SECOND;
    widgets.toast_tick(&mut scene, 1., later, true, false, None);
    assert_eq!(
        widgets
            .show_toast_at(
                &mut scene,
                ToastSpec::new("Uploaded").key("upload").duration(SECOND),
                later
            )
            .unwrap(),
        id
    );
    assert!(!scene.contains_node(id.0));
    assert_eq!(widgets.toasts.entries.len(), 1);
    let entry = &widgets.toasts.entries[0];
    assert!(
        matches!(widgets.widget(&scene, entry.nodes.title), Some(Widget::Status { label, .. }) if label == "Uploaded")
    );
    assert_eq!(
        widgets
            .toast_tick(&mut scene, 1., later, true, false, None)
            .0,
        Some(later + SECOND)
    );
    assert!(widgets.close_toast(&mut scene, id));
    assert!(!widgets.close_toast(&mut scene, id));
}

#[test]
fn invalid_replacement_does_not_retire_a_live_card() {
    let (mut widgets, mut scene, now) = setup();
    let id = widgets
        .show_toast_at(
            &mut scene,
            ToastSpec::new("Working").key("job").persistent(),
            now,
        )
        .unwrap();
    widgets.toast_tick(&mut scene, 1., now, true, false, None);
    assert!(matches!(
        widgets.show_toast_at(&mut scene, ToastSpec::new(" ").key("job"), now),
        Err(WidgetError::InvalidLabel)
    ));
    assert!(matches!(
        widgets.show_toast_at(
            &mut scene,
            ToastSpec::new("Valid label")
                .key("job")
                .action(ToastAction::new("Undo", UNDO)),
            now
        ),
        Err(WidgetError::InvalidCommand { id: UNDO })
    ));
    assert_eq!(widgets.toasts.entries.len(), 1);
    assert!(scene.widget_clip(id.0).is_some());
    let mut other = Scene::new(VIEW).unwrap();
    assert!(!widgets.close_toast(&mut other, id));
    assert!(widgets.close_toast(&mut scene, id));
}

#[test]
fn newest_three_expand_on_hover_with_queued_expiry_and_focus_pause() {
    let (mut widgets, mut scene, now) = setup();
    for (label, lifetime) in [
        ("a", SECOND),
        ("b", 3 * SECOND),
        ("c", 5 * SECOND),
        ("d", 7 * SECOND),
    ] {
        widgets
            .show_toast_at(&mut scene, ToastSpec::new(label).duration(lifetime), now)
            .unwrap();
    }
    assert_eq!(
        widgets.toast_tick(&mut scene, 1., now, true, true, None).0,
        Some(now + SECOND)
    );
    let cards: Vec<_> = widgets
        .toasts
        .entries
        .iter()
        .map(|entry| (entry.nodes.root, entry.nodes.close))
        .collect();
    assert!(scene.widget_clip(cards[0].0).is_none());
    assert!(
        cards[1..]
            .iter()
            .all(|&(root, _)| scene.widget_clip(root).is_some())
    );
    assert!(scene.widget_clip(cards[2].1).is_none());
    assert!(scene.widget_clip(cards[3].1).is_some());
    let point = center(&scene, cards[3].0);
    let hover_at = now + SECOND / 2;
    assert_eq!(
        widgets.toast_tick(&mut scene, 1., hover_at, true, true, Some(point)),
        (Some(now + SECOND), true)
    );
    assert!(scene.widget_clip(cards[2].1).is_some());
    assert!(
        scene.widget_clip(cards[2].0).unwrap().bottom < scene.widget_clip(cards[3].0).unwrap().top
    );
    widgets.focus_widget(&mut scene, Some(cards[2].1)).unwrap();
    assert_eq!(
        widgets.toast_tick(&mut scene, 1., now + SECOND, true, true, None),
        (None, false)
    );
    assert!(!scene.contains_node(cards[0].0));
    assert!(
        cards[1..]
            .iter()
            .all(|&(root, _)| scene.contains_node(root))
    );
    assert_eq!(scene.focus(), Some(cards[2].1));
    widgets.focus_widget(&mut scene, None).unwrap();
    let resumed = now + 12 * SECOND;
    assert_eq!(
        widgets
            .toast_tick(&mut scene, 1., resumed, true, true, None)
            .0,
        Some(resumed + 5 * SECOND / 2)
    );
    assert!(scene.widget_clip(cards[2].1).is_none());
    assert_eq!(
        widgets
            .toast_tick(&mut scene, 1., resumed + 5 * SECOND / 2, true, true, None)
            .0,
        Some(resumed + 9 * SECOND / 2)
    );
    assert!(!scene.contains_node(cards[1].0));
}

#[test]
fn newly_promoted_toast_pauses_while_the_pointer_is_still_over_the_stack() {
    let (mut widgets, mut scene, now) = setup();
    let queued = widgets
        .show_toast_at(
            &mut scene,
            ToastSpec::new("Queued").duration(2 * SECOND),
            now,
        )
        .unwrap();
    for title in ["First", "Second"] {
        widgets
            .show_toast_at(&mut scene, ToastSpec::new(title).persistent(), now)
            .unwrap();
    }
    let expiring = widgets
        .show_toast_at(&mut scene, ToastSpec::new("Expiring").duration(SECOND), now)
        .unwrap();
    widgets.toast_tick(&mut scene, 1., now, true, true, None);
    assert!(scene.widget_clip(queued.0).is_none());
    let point = center(&scene, expiring.0);
    assert_eq!(
        widgets
            .toast_tick(&mut scene, 1., now + SECOND, true, true, Some(point))
            .0,
        None
    );
    assert!(!scene.contains_node(expiring.0));
    assert!(scene.widget_clip(queued.0).is_some());
    assert_eq!(
        widgets.toast_tick(&mut scene, 1., now + 3 * SECOND, true, true, Some(point)),
        (None, false)
    );
    assert!(scene.widget_clip(queued.0).is_some());
    assert_eq!(
        widgets
            .toast_tick(&mut scene, 1., now + 3 * SECOND, true, true, None)
            .0,
        Some(now + 4 * SECOND)
    );
}

#[test]
fn expired_newcomer_does_not_displace_a_focused_card() {
    let (mut widgets, mut scene, now) = setup();
    for title in ["Oldest", "Middle", "Front"] {
        widgets
            .show_toast_at(&mut scene, ToastSpec::new(title).persistent(), now)
            .unwrap();
    }
    widgets.toast_tick(&mut scene, 1., now, true, true, None);
    let front = widgets.toasts.entries[2].nodes.root;
    let point = center(&scene, front);
    widgets.toast_tick(&mut scene, 1., now, true, true, Some(point));
    let oldest = widgets.toasts.entries[0].nodes.close;
    widgets.focus_widget(&mut scene, Some(oldest)).unwrap();
    let bounds = scene.widget_clip(oldest).unwrap();
    let expired = widgets
        .show_toast_at(&mut scene, ToastSpec::new("Too late").duration(SECOND), now)
        .unwrap();
    scene.take_damage();
    assert!(!widgets.reflow_toasts(&mut scene, 1., true));
    assert!(scene.widget_clip(expired.0).is_none());
    assert_eq!(scene.focus(), Some(oldest));
    assert_eq!(
        widgets.toast_tick(&mut scene, 1., now + 2 * SECOND, true, true, None),
        (None, false)
    );
    assert!(!scene.contains_node(expired.0));
    assert_eq!(scene.focus(), Some(oldest));
    assert_eq!(scene.widget_clip(oldest), Some(bounds));
    assert!(!scene.has_damage());
}

#[test]
fn close_overlay_restores_hidden_toast_focus_without_replacing_new_focus() {
    let (mut widgets, mut scene, now) = setup();
    let app = add_button(&mut widgets, &mut scene);
    let modal = insert(&mut scene, None, TRANSPARENT, false, true, false).unwrap();
    scene.set_bounds(modal, VIEW).unwrap();
    widgets
        .bind(
            &scene,
            modal,
            Widget::Overlay(crate::widgets::OverlayKind::Dialog),
        )
        .unwrap();
    let older = widgets
        .show_toast_at(&mut scene, ToastSpec::new("Older").persistent(), now)
        .unwrap();
    let newer = widgets
        .show_toast_at(&mut scene, ToastSpec::new("Newer").persistent(), now)
        .unwrap();
    widgets.toast_tick(&mut scene, 1., now, true, true, None);
    let point = center(&scene, newer.0);
    widgets.toast_tick(&mut scene, 1., now, true, true, Some(point));
    let close = widgets.toasts.entries[0].nodes.close;
    widgets.focus_widget(&mut scene, Some(close)).unwrap();

    widgets.open_overlay(&mut scene, modal).unwrap();
    widgets.toast_tick(&mut scene, 1., now + SECOND, true, true, None);
    assert!(scene.widget_clip(older.0).is_none());
    widgets.close_overlay(&mut scene, modal).unwrap();
    widgets.toast_tick(&mut scene, 1., now + SECOND, true, true, None);
    assert_eq!(scene.focus(), Some(close));
    assert!(scene.widget_clip(close).is_some());

    widgets.open_overlay(&mut scene, modal).unwrap();
    widgets.toast_tick(&mut scene, 1., now + 2 * SECOND, true, true, None);
    widgets.close_overlay(&mut scene, modal).unwrap();
    widgets.focus_widget(&mut scene, Some(app)).unwrap();
    widgets.toast_tick(&mut scene, 1., now + 2 * SECOND, true, true, None);
    assert_eq!(scene.focus(), Some(app));
    assert!(scene.widget_clip(close).is_none()); // Older card is collapsed.
}

#[test]
fn modal_and_occluded_windows_do_not_expose_toast_input() {
    let (mut widgets, mut scene, now) = setup();
    let modal = insert(&mut scene, None, TRANSPARENT, true, true, false).unwrap();
    scene.set_bounds(modal, VIEW).unwrap();
    let id = widgets
        .show_toast_at(&mut scene, ToastSpec::new("Temporary"), now)
        .unwrap();
    widgets.toast_tick(&mut scene, 1., now, true, true, None);
    let point = center(&scene, id.0);
    scene.set_modal(Some(modal)).unwrap();
    widgets.toast_tick(&mut scene, 1., now + SECOND, true, true, Some(point));
    assert!(scene.widget_clip(id.0).is_none());
    assert_eq!(scene.hit_test(point), Some(modal));
    scene.set_modal(None).unwrap();
    assert_eq!(
        widgets
            .toast_tick(&mut scene, 1., now + 2 * SECOND, false, false, None)
            .0,
        None
    );
    assert!(scene.widget_clip(id.0).is_none());
    assert_eq!(
        widgets
            .toast_tick(&mut scene, 1., now + DEFAULT_DURATION, true, true, None)
            .0,
        None
    );
    assert!(!scene.contains_node(id.0));
}

#[test]
fn position_and_scale_reflow_the_overlay_with_a_narrow_viewport() {
    let (mut widgets, mut scene, now) = setup();
    let id = widgets
        .show_toast_at(&mut scene, ToastSpec::new("Resize").persistent(), now)
        .unwrap();
    widgets.toast_tick(&mut scene, 1., now, true, false, None);
    let first = scene.widget_bounds(id.0).unwrap();
    assert_eq!(
        (first.right, first.bottom, first.right - first.left),
        (624, 384, 360)
    );
    widgets.set_toast_position(ToastPosition::TopCenter);
    let narrow = RectPx {
        left: -23,
        right: 277,
        top: 7,
        bottom: 81,
    };
    scene.set_viewport(narrow).unwrap();
    widgets.toast_tick(&mut scene, 1.5, now, true, false, None);
    let bounds = scene.widget_bounds(id.0).unwrap();
    assert_eq!((bounds.left, bounds.top, bounds.right), (1, 31, 253));
    assert_eq!(bounds.intersect(narrow), Some(bounds));
}

#[test]
fn action_uses_the_declared_control_and_dismissal_obeys_pointer_and_keyboard_routing() {
    let (mut widgets, mut scene, now) = setup();
    let app = add_button(&mut widgets, &mut scene);
    let mut input = InputState::default();
    send(
        &mut widgets,
        &mut scene,
        &mut input,
        Input::WindowFocused { focused: true },
    );
    widgets.focus_widget(&mut scene, Some(app)).unwrap();
    let toast = || ToastSpec::new("Deleted").action(ToastAction::new("Undo", UNDO));
    let id = widgets.show_toast_at(&mut scene, toast(), now).unwrap();
    assert_eq!(
        widgets.toast_tick(&mut scene, 1., now, true, true, None).0,
        Some(now + ACTION_DURATION)
    );
    assert_eq!(scene.focus(), Some(app));
    let (action, _) = widgets.toasts.entries[0].nodes.action.unwrap();
    let position = center(&scene, action);
    assert_eq!(
        send(
            &mut widgets,
            &mut scene,
            &mut input,
            Input::PointerMoved { position }
        ),
        None
    );
    let pointer = |phase| Input::PointerButton {
        button: PointerButton::Primary,
        phase,
    };
    assert_eq!(
        send(
            &mut widgets,
            &mut scene,
            &mut input,
            pointer(Phase::Pressed)
        ),
        None
    );
    let away = PointPx { x: 120, y: 120 };
    send(
        &mut widgets,
        &mut scene,
        &mut input,
        Input::PointerMoved { position: away },
    );
    assert_eq!(
        send(
            &mut widgets,
            &mut scene,
            &mut input,
            pointer(Phase::Released)
        ),
        None
    );
    assert!(scene.contains_node(id.0));
    assert_eq!(scene.focus(), Some(action));
    send(
        &mut widgets,
        &mut scene,
        &mut input,
        key(Key::Space, Phase::Pressed),
    );
    assert!(
        matches!(send(&mut widgets, &mut scene, &mut input, key(Key::Space, Phase::Released)), Some(WidgetMessage::Control(event)) if event.control == UNDO && event.node == app && event.change == ControlChange::Activated)
    );
    assert!(!scene.contains_node(id.0));
    assert_eq!(scene.focus(), None);

    let id = widgets.show_toast_at(&mut scene, toast(), now).unwrap();
    widgets.toast_tick(&mut scene, 1., now, true, true, None);
    let action = widgets.toasts.entries[0].nodes.action.unwrap().0;
    let position = center(&scene, action);
    send(
        &mut widgets,
        &mut scene,
        &mut input,
        Input::PointerMoved { position },
    );
    send(
        &mut widgets,
        &mut scene,
        &mut input,
        pointer(Phase::Pressed),
    );
    assert!(
        matches!(send(&mut widgets, &mut scene, &mut input, pointer(Phase::Released)), Some(WidgetMessage::Control(event)) if event.node == app)
    );
    assert!(!scene.contains_node(id.0));

    let id = widgets.show_toast_at(&mut scene, toast(), now).unwrap();
    widgets
        .perform(&mut scene, UNDO, ControlAction::SetEnabled(false))
        .unwrap();
    widgets.toast_tick(&mut scene, 1., now, true, true, None);
    let close = widgets.toasts.entries[0].nodes.close;
    send(
        &mut widgets,
        &mut scene,
        &mut input,
        key(Key::Tab(FocusDirection::Forward), Phase::Pressed),
    );
    assert_eq!(scene.focus(), Some(close));
    assert_eq!(
        send(
            &mut widgets,
            &mut scene,
            &mut input,
            key(Key::Escape, Phase::Pressed)
        ),
        None
    );
    assert!(!scene.contains_node(id.0));
    assert_eq!(scene.focus(), None);
    assert_eq!(scene.capture_owner(), None);
}

#[cfg(feature = "accessibility")]
#[test]
fn ax_live_status_and_buttons_share_the_retained_lifecycle() {
    use accesskit::{Action, ActionRequest, Live, NodeId as AxId, Role, TreeId};
    let (mut widgets, mut scene, now) = setup();
    let source = add_button(&mut widgets, &mut scene);
    let spec = ToastSpec::new("Upload failed")
        .description("Try again")
        .tone(StatusKind::Error)
        .action(ToastAction::new("Retry", UNDO))
        .persistent();
    let id = widgets.show_toast_at(&mut scene, spec, now).unwrap();
    widgets.toast_tick(&mut scene, 1., now, true, true, None);
    let nodes = &widgets.toasts.entries[0].nodes;
    let root = AxId(nodes.root.a11y_number());
    let title = AxId(nodes.title.a11y_number());
    let action = AxId(nodes.action.unwrap().0.a11y_number());
    let close = AxId(nodes.close.a11y_number());
    let tree = widgets.ax_project(&mut scene, "Window", VIEW, 1.);
    let find = |id| &tree.nodes.iter().find(|(ax, _)| *ax == id).unwrap().1;
    let status = find(root);
    assert_eq!(status.role(), Role::Status);
    assert_eq!(status.live(), Some(Live::Assertive));
    assert_eq!(status.label(), Some("Upload failed"));
    assert_eq!(status.description(), Some("Try again"));
    assert!(!tree.nodes.iter().any(|(ax, _)| *ax == title));
    assert!(find(close).supports_action(Action::Click));
    assert!(find(action).supports_action(Action::Focus));
    let click = |node| ActionRequest {
        action: Action::Click,
        target_node: node,
        target_tree: TreeId::ROOT,
        data: None,
    };
    widgets
        .perform(&mut scene, UNDO, ControlAction::SetEnabled(false))
        .unwrap();
    assert_eq!(widgets.ax_action(&mut scene, click(action), 1.), None);
    assert!(scene.contains_node(id.0));
    widgets
        .perform(&mut scene, UNDO, ControlAction::SetEnabled(true))
        .unwrap();
    assert!(
        matches!(widgets.ax_action(&mut scene, click(action), 1.), Some(WidgetMessage::Control(event)) if event.control == UNDO && event.node == source)
    );
    assert!(widgets.ax_action(&mut scene, click(close), 1.).is_none());
    assert!(
        !widgets
            .ax_project(&mut scene, "Window", VIEW, 1.)
            .nodes
            .iter()
            .any(|(ax, _)| *ax == root)
    );
}
