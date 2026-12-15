use super::*;
use crate::{input::InputState, scene::NodeSpec};

const VIEW: RectPx = RectPx {
    left: 0,
    top: 0,
    right: 180,
    bottom: 90,
};

fn slot(scene: &mut Scene, parent: Option<NodeId>, bounds: RectPx, interactive: bool) -> NodeId {
    scene
        .insert(NodeSpec {
            parent,
            bounds,
            visible: true,
            hit_testable: interactive,
            focusable: interactive,
            fill: color(0, 0, 0),
        })
        .unwrap()
}

fn bind(
    widgets: &mut Widgets,
    scene: &Scene,
    node: NodeId,
    key: u32,
    kind: ControlKind,
    enabled: bool,
) {
    widgets
        .bind_managed(
            scene,
            node,
            Widget::Control {
                id: ControlId(key),
                label: format!("Choice {key}"),
                skin: None,
                spec: ControlSpec { kind, enabled },
            },
        )
        .unwrap();
}

#[test]
fn managed_tabs_switch_visibility_and_selection_once_and_reject_missing_pages() {
    let mut scene = Scene::new(VIEW).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let content = RectPx { top: 30, ..VIEW };
    let a = slot(&mut scene, None, content, false);
    let b = slot(&mut scene, None, content, false);
    let input_a = slot(&mut scene, Some(a), content, true);
    let disabled = slot(&mut scene, Some(b), content, true);
    let enabled = slot(&mut scene, Some(b), content, true);
    bind(
        &mut widgets,
        &scene,
        disabled,
        3,
        ControlKind::Button(crate::controls::ButtonStyle::Secondary),
        false,
    );
    bind(
        &mut widgets,
        &scene,
        enabled,
        4,
        ControlKind::Button(crate::controls::ButtonStyle::Secondary),
        true,
    );
    let group = RadioGroup(9);
    let a_tab = slot(
        &mut scene,
        None,
        RectPx {
            right: 80,
            bottom: 28,
            ..VIEW
        },
        true,
    );
    let b_tab = slot(
        &mut scene,
        None,
        RectPx {
            left: 80,
            bottom: 28,
            ..VIEW
        },
        true,
    );
    bind(
        &mut widgets,
        &scene,
        a_tab,
        1,
        ControlKind::Tab {
            group,
            selected: true,
        },
        true,
    );
    bind(
        &mut widgets,
        &scene,
        b_tab,
        2,
        ControlKind::Tab {
            group,
            selected: false,
        },
        true,
    );
    assert!(
        widgets
            .bind_tab_pages(&mut scene, group, &[(ControlId(1), a)])
            .is_err()
    );
    assert!(
        scene.widget_clip(b).is_some(),
        "failed binding must not hide pages"
    );
    widgets
        .bind_tab_pages(&mut scene, group, &[(ControlId(1), a), (ControlId(2), b)])
        .unwrap();
    assert!(scene.widget_clip(a).is_some());
    assert!(scene.widget_clip(b).is_none());
    scene.set_focus(Some(input_a)).unwrap();
    let change = widgets
        .perform(&mut scene, ControlId(2), ControlAction::Activate)
        .unwrap();
    assert_eq!(
        change.change,
        ControlChange::Selected {
            previous: Some(ControlId(1))
        }
    );
    assert!(scene.widget_clip(a).is_none());
    assert_eq!(
        scene.focus(),
        Some(enabled),
        "managed page focus skips disabled buttons"
    );
    assert_eq!(widgets.clear_choice(&mut scene, group), None);
    let mut input = InputState::default();
    input.apply(&mut scene, Input::WindowFocused { focused: true });
    scene.set_focus(Some(a_tab)).unwrap();
    for phase in [Phase::Pressed, Phase::Released] {
        let key = Input::Key {
            key: Key::Enter,
            phase,
        };
        let route = input.apply(&mut scene, key);
        let message = widgets.dispatch(&mut scene, key, route, None, 1.).unwrap();
        assert_eq!(message.is_some(), phase == Phase::Released);
    }
    assert_eq!(scene.focus(), Some(a_tab));
    assert!(scene.widget_clip(a).is_some());
    assert!(scene.widget_clip(b).is_none());
    let pointer = PointPx { x: 100, y: 10 };
    send(
        &mut widgets,
        &mut scene,
        &mut input,
        Input::PointerMoved { position: pointer },
    );
    assert_eq!(
        send(
            &mut widgets,
            &mut scene,
            &mut input,
            primary(Phase::Pressed)
        ),
        None
    );
    assert!(
        matches!(send(&mut widgets, &mut scene, &mut input, primary(Phase::Released)), Some(WidgetMessage::Control(event)) if event.control == ControlId(2))
    );
    assert!(scene.widget_clip(b).is_some());
    #[cfg(feature = "accessibility")]
    assert!(
        matches!(ax_click(&mut widgets, &mut scene, a_tab), Some(WidgetMessage::Control(event)) if event.control == ControlId(1))
    );
    #[cfg(not(feature = "accessibility"))]
    widgets
        .perform(&mut scene, ControlId(1), ControlAction::Activate)
        .unwrap();
    scene.remove(b).unwrap();
    assert!(
        matches!(widgets.verify_visibility_endpoints(&scene), Err(WidgetError::UnknownNode { node }) if node == b)
    );
    assert!(widgets.verify_nodes(&scene).is_err());
    scene.set_focus(Some(b_tab)).unwrap();
    for phase in [Phase::Pressed, Phase::Released] {
        assert_eq!(
            send(
                &mut widgets,
                &mut scene,
                &mut input,
                Input::Key {
                    key: Key::Enter,
                    phase
                }
            ),
            None
        );
    }
    #[cfg(feature = "accessibility")]
    assert_eq!(ax_click(&mut widgets, &mut scene, b_tab), None);
    assert!(
        widgets
            .perform(&mut scene, ControlId(2), ControlAction::Activate)
            .is_err()
    );
    assert!(scene.widget_clip(a).is_some());
    assert_eq!(widgets.controls.choice(group), Some(ControlId(1)));
}

#[test]
fn managed_disclosure_changes_content_with_the_same_action() {
    let mut scene = Scene::new(VIEW).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let trigger = slot(&mut scene, None, RectPx { bottom: 28, ..VIEW }, true);
    let body = slot(&mut scene, None, RectPx { top: 30, ..VIEW }, false);
    bind(
        &mut widgets,
        &scene,
        trigger,
        1,
        ControlKind::Disclosure { expanded: false },
        true,
    );
    let id = ControlId(1);
    assert!(
        widgets
            .bind_disclosure_content(&mut scene, id, trigger)
            .is_err()
    );
    widgets
        .bind_disclosure_content(&mut scene, id, body)
        .unwrap();
    assert!(scene.widget_clip(body).is_none());
    let mut input = InputState::default();
    send(
        &mut widgets,
        &mut scene,
        &mut input,
        Input::WindowFocused { focused: true },
    );
    send(
        &mut widgets,
        &mut scene,
        &mut input,
        Input::PointerMoved {
            position: PointPx { x: 9, y: 10 },
        },
    );
    assert_eq!(
        send(
            &mut widgets,
            &mut scene,
            &mut input,
            primary(Phase::Pressed)
        ),
        None
    );
    assert!(
        matches!(send(&mut widgets, &mut scene, &mut input, primary(Phase::Released)), Some(WidgetMessage::Control(event)) if event.control == id && event.change == ControlChange::Expanded(true))
    );
    assert!(scene.widget_clip(body).is_some());
    #[cfg(feature = "accessibility")]
    assert!(
        matches!(ax_click(&mut widgets, &mut scene, trigger), Some(WidgetMessage::Control(event)) if event.control == id && event.change == ControlChange::Expanded(false))
    );
    #[cfg(not(feature = "accessibility"))]
    widgets
        .perform(&mut scene, id, ControlAction::Activate)
        .unwrap();
    assert!(scene.widget_clip(body).is_none());
    assert_eq!(
        widgets
            .perform(&mut scene, id, ControlAction::SetExpanded(true))
            .unwrap()
            .change,
        ControlChange::Expanded(true)
    );
    assert!(scene.widget_clip(body).is_some());
    assert_eq!(
        widgets
            .perform(&mut scene, id, ControlAction::SetExpanded(true))
            .unwrap()
            .change,
        ControlChange::Unchanged
    );
    assert_eq!(
        widgets
            .perform(&mut scene, id, ControlAction::SetExpanded(false))
            .unwrap()
            .change,
        ControlChange::Expanded(false)
    );
    assert!(scene.widget_clip(body).is_none());
    scene.remove(body).unwrap();
    assert_eq!(
        send(
            &mut widgets,
            &mut scene,
            &mut input,
            primary(Phase::Pressed)
        ),
        None
    );
    assert_eq!(
        send(
            &mut widgets,
            &mut scene,
            &mut input,
            primary(Phase::Released)
        ),
        None
    );
    #[cfg(feature = "accessibility")]
    assert_eq!(ax_click(&mut widgets, &mut scene, trigger), None);
    assert!(
        widgets
            .perform(&mut scene, id, ControlAction::Activate)
            .is_err()
    );
    assert!(
        widgets
            .perform(&mut scene, id, ControlAction::SetExpanded(true))
            .is_err()
    );
    assert_eq!(
        widgets.state(id).unwrap().kind,
        ControlKind::Disclosure { expanded: false }
    );
}

fn primary(phase: Phase) -> Input {
    Input::PointerButton {
        button: PointerButton::Primary,
        phase,
    }
}

fn send(
    widgets: &mut Widgets,
    scene: &mut Scene,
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

#[cfg(feature = "accessibility")]
fn ax_click(widgets: &mut Widgets, scene: &mut Scene, node: NodeId) -> Option<WidgetMessage> {
    use accesskit::{Action, ActionRequest, NodeId as AxId, TreeId};
    widgets.ax_action(
        scene,
        ActionRequest {
            action: Action::Click,
            target_node: AxId(node.a11y_number()),
            target_tree: TreeId::ROOT,
            data: None,
        },
        1.,
    )
}
