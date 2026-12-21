use super::*;
use crate::{
    controls::ControlChange,
    input::{Input, InputState, Phase, PointerButton},
    scene::{NodeSpec, PointPx, RectPx, Rgba},
    widgets::{Theme, WidgetMessage},
};

const VIEW: RectPx = RectPx {
    left: 0,
    top: 0,
    right: 160,
    bottom: 160,
};

fn slot(scene: &mut Scene, parent: Option<NodeId>, top: i32, interactive: bool) -> NodeId {
    scene
        .insert(NodeSpec {
            parent,
            bounds: RectPx {
                top,
                bottom: top + 20,
                ..VIEW
            },
            visible: true,
            focusable: interactive,
            hit_testable: interactive,
            fill: Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            },
        })
        .unwrap()
}

fn section(scene: &mut Scene, id: u32, expanded: bool) -> DisclosureSectionSpec {
    let top = (id as i32 - 1) * 50;
    DisclosureSectionSpec {
        id: ControlId(id),
        trigger: slot(scene, None, top, true),
        content: slot(scene, None, top + 22, false),
        label: format!("Section {id}"),
        expanded,
    }
}

fn send(
    scene: &mut Scene,
    widgets: &mut Widgets,
    input: &mut InputState,
    event: Input,
) -> Option<WidgetMessage> {
    let route = input.apply_filtered(scene, event, |scene, node| {
        widgets.accepts_input_owner(scene, node)
    });
    widgets
        .dispatch(scene, event, route, input.pointer(), 1.)
        .unwrap()
}

#[test]
fn collapsible_retains_body_and_clears_hidden_input_owners() {
    let mut scene = Scene::new(VIEW).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let spec = section(&mut scene, 1, true);
    let child = slot(&mut scene, Some(spec.content), 22, true);
    let collapsible = Collapsible::bind(&mut scene, &mut widgets, spec).unwrap();
    assert_eq!(collapsible.expanded(&scene, &widgets), Some(true));
    scene.set_focus(Some(child)).unwrap();
    scene.set_capture(Some(child)).unwrap();
    let event = collapsible
        .set_expanded(&mut scene, &mut widgets, false)
        .unwrap();
    assert_eq!(event.change, ControlChange::Expanded(false));
    assert_eq!(scene.focus(), None);
    assert_eq!(scene.capture_owner(), None);
    assert!(scene.contains_node(child));
    assert!(scene.widget_clip(child).is_none());
    collapsible
        .set_expanded(&mut scene, &mut widgets, true)
        .unwrap();
    assert!(scene.widget_clip(child).is_some());

    let mut foreign_widgets = Widgets::new(Theme::default()).unwrap();
    assert_eq!(collapsible.expanded(&scene, &foreign_widgets), None);
    assert!(
        collapsible
            .set_expanded(&mut scene, &mut foreign_widgets, false)
            .is_err()
    );
    scene.remove(collapsible.content).unwrap();
    assert_eq!(collapsible.expanded(&scene, &widgets), None);
}

#[test]
fn single_accordion_pointer_keyboard_and_programmatic_actions_share_expansion() {
    let mut scene = Scene::new(VIEW).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let a = section(&mut scene, 1, true);
    let b = section(&mut scene, 2, false);
    let (a_body, b_body, b_header) = (a.content, b.content, b.trigger);
    let accordion =
        Accordion::bind(&mut scene, &mut widgets, AccordionMode::Single, vec![a, b]).unwrap();
    let mut input = InputState::default();
    send(
        &mut scene,
        &mut widgets,
        &mut input,
        Input::WindowFocused { focused: true },
    );
    send(
        &mut scene,
        &mut widgets,
        &mut input,
        Input::PointerMoved {
            position: PointPx { x: 5, y: 55 },
        },
    );
    for phase in [Phase::Pressed, Phase::Released] {
        let message = send(
            &mut scene,
            &mut widgets,
            &mut input,
            Input::PointerButton {
                button: PointerButton::Primary,
                phase,
            },
        );
        if phase == Phase::Released {
            assert!(
                matches!(message, Some(WidgetMessage::Control(event)) if event.control == ControlId(2) && event.change == ControlChange::Expanded(true))
            );
        } else {
            assert_eq!(message, None);
        }
    }
    assert_eq!(scene.focus(), Some(b_header));
    assert!(scene.widget_clip(a_body).is_none());
    assert!(scene.widget_clip(b_body).is_some());
    for phase in [Phase::Pressed, Phase::Released] {
        send(
            &mut scene,
            &mut widgets,
            &mut input,
            Input::Key {
                key: Key::Space,
                phase,
            },
        );
    }
    assert_eq!(
        accordion
            .sections()
            .iter()
            .map(|section| section.expanded(&scene, &widgets))
            .collect::<Vec<_>>(),
        [Some(false), Some(false)]
    );
    assert!(scene.widget_clip(b_body).is_none());

    accordion.sections()[0]
        .set_expanded(&mut scene, &mut widgets, true)
        .unwrap();
    widgets
        .perform(&mut scene, ControlId(1), ControlAction::SetEnabled(false))
        .unwrap();
    widgets
        .perform(&mut scene, ControlId(2), ControlAction::SetExpanded(true))
        .unwrap();
    assert_eq!(
        widgets.state(ControlId(1)),
        Some(ControlSpec {
            kind: ControlKind::Disclosure { expanded: false },
            enabled: false
        })
    );
    assert!(scene.widget_clip(a_body).is_none());
    assert!(scene.widget_clip(b_body).is_some());
}

#[test]
fn multiple_accordion_opens_independently_and_moves_focus_by_header_order() {
    let mut scene = Scene::new(VIEW).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let a = section(&mut scene, 1, true);
    let b = section(&mut scene, 2, false);
    let c = section(&mut scene, 3, false);
    let (a_header, b_header, c_header) = (a.trigger, b.trigger, c.trigger);
    let accordion = Accordion::bind(
        &mut scene,
        &mut widgets,
        AccordionMode::Multiple,
        vec![a, b, c],
    )
    .unwrap();
    let mut input = InputState::default();
    send(
        &mut scene,
        &mut widgets,
        &mut input,
        Input::WindowFocused { focused: true },
    );
    widgets.focus_widget(&mut scene, Some(a_header)).unwrap();
    for (key, header) in [
        (Key::Down, b_header),
        (Key::End, c_header),
        (Key::Down, c_header),
        (Key::Up, b_header),
        (Key::Home, a_header),
        (Key::Up, a_header),
    ] {
        let event = send(
            &mut scene,
            &mut widgets,
            &mut input,
            Input::Key {
                key,
                phase: Phase::Pressed,
            },
        );
        assert_eq!(event, None);
        assert_eq!(scene.focus(), Some(header));
    }
    widgets
        .perform(&mut scene, ControlId(2), ControlAction::SetEnabled(false))
        .unwrap();
    send(
        &mut scene,
        &mut widgets,
        &mut input,
        Input::Key {
            key: Key::Down,
            phase: Phase::Pressed,
        },
    );
    assert_eq!(scene.focus(), Some(c_header));
    assert_eq!(
        accordion.sections()[2].expanded(&scene, &widgets),
        Some(false)
    );
    for phase in [Phase::Pressed, Phase::Released] {
        send(
            &mut scene,
            &mut widgets,
            &mut input,
            Input::Key {
                key: Key::Enter,
                phase,
            },
        );
    }
    assert_eq!(
        accordion.sections()[0].expanded(&scene, &widgets),
        Some(true)
    );
    assert_eq!(
        accordion.sections()[2].expanded(&scene, &widgets),
        Some(true)
    );
}

#[test]
fn invalid_accordion_does_not_bind_or_change_earlier_sections() {
    let mut scene = Scene::new(VIEW).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let a = section(&mut scene, 1, false);
    let mut b = section(&mut scene, 2, false);
    let (header, body) = (a.trigger, a.content);
    b.content = body;
    assert!(Accordion::bind(&mut scene, &mut widgets, AccordionMode::Single, vec![a, b]).is_err());
    assert_eq!(widgets.state(ControlId(1)), None);
    assert!(widgets.widget(&scene, header).is_none());
    assert!(scene.widget_clip(body).is_some());

    let a = section(&mut scene, 1, true);
    let b = section(&mut scene, 2, true);
    assert!(Accordion::bind(&mut scene, &mut widgets, AccordionMode::Single, vec![a, b]).is_err());
    assert_eq!(widgets.state(ControlId(1)), None);
}

#[cfg(feature = "accessibility")]
#[test]
fn accessibility_click_switches_single_accordion_and_projects_both_states() {
    use accesskit::{Action, ActionRequest, NodeId as AxId, Role, TreeId};

    let mut scene = Scene::new(VIEW).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let a = section(&mut scene, 1, true);
    let b = section(&mut scene, 2, false);
    let first = AxId(a.trigger.a11y_number());
    let second = AxId(b.trigger.a11y_number());
    Accordion::bind(&mut scene, &mut widgets, AccordionMode::Single, vec![a, b]).unwrap();
    let message = widgets.ax_action(
        &mut scene,
        ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node: second,
            data: None,
        },
        1.,
    );
    assert!(
        matches!(message, Some(WidgetMessage::Control(event)) if event.control == ControlId(2) && event.change == ControlChange::Expanded(true))
    );
    let tree = widgets.ax_project(&mut scene, "Accordion", VIEW, 1.);
    for (id, expanded) in [(first, false), (second, true)] {
        let (_, node) = tree
            .nodes
            .iter()
            .find(|(node_id, _)| *node_id == id)
            .unwrap();
        assert_eq!(node.role(), Role::DisclosureTriangle);
        assert_eq!(node.is_expanded(), Some(expanded));
    }
}
