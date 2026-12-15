use super::*;
use crate::{
    controls::{ButtonStyle, ControlChange, ControlSpec},
    input::{Input, InputState, Key, Phase},
    scene::{NodeSpec, RectPx, Rgba},
    widgets::{Theme, WidgetMessage},
};

const VIEW: RectPx = RectPx {
    left: 0,
    top: 0,
    right: 120,
    bottom: 130,
};
const ROOT: ControlId = ControlId(1);
const FIRST: ControlId = ControlId(4);
const LAST: ControlId = ControlId(2);
const GROUP: RadioGroup = RadioGroup(11);

fn add(
    scene: &mut Scene,
    parent: Option<NodeId>,
    top: i32,
    bottom: i32,
    visible: bool,
    focusable: bool,
) -> NodeId {
    scene
        .insert(NodeSpec {
            parent,
            bounds: RectPx {
                top,
                bottom,
                ..VIEW
            },
            visible,
            focusable,
            hit_testable: true,
            fill: Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            },
        })
        .unwrap()
}

fn control(id: ControlId, label: &str, kind: ControlKind, enabled: bool) -> Widget {
    Widget::Control {
        id,
        label: label.into(),
        spec: ControlSpec { kind, enabled },
        skin: None,
    }
}

fn fixture(options: bool) -> (Scene, Widgets, NodeId, NodeId) {
    let mut scene = Scene::new(VIEW).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let root = add(&mut scene, None, 0, 30, true, true);
    widgets
        .bind(
            &scene,
            root,
            control(
                ROOT,
                "Format",
                ControlKind::Button(ButtonStyle::Secondary),
                true,
            ),
        )
        .unwrap();
    let menu = add(&mut scene, None, 31, 121, false, false);
    widgets
        .bind(&scene, menu, Widget::Overlay(OverlayKind::Menu))
        .unwrap();
    if options {
        for (index, label) in ["PNG", "BMP", "WebP"].into_iter().enumerate() {
            let top = 31 + index as i32 * 30;
            // Intentionally focusable: menu navigation must skip the disabled option by model.
            let option = add(&mut scene, Some(menu), top, top + 30, true, true);
            widgets
                .bind(
                    &scene,
                    option,
                    control(
                        [FIRST, ControlId(3), LAST][index],
                        label,
                        ControlKind::Radio {
                            group: GROUP,
                            selected: index == 0,
                        },
                        index != 1,
                    ),
                )
                .unwrap();
        }
    }
    widgets
        .bind_dropdown(
            &mut scene,
            DropdownSpec {
                trigger: ROOT,
                menu,
                group: GROUP,
                row_height: 30,
            },
        )
        .unwrap();
    (scene, widgets, root, menu)
}

fn key(
    scene: &mut Scene,
    widgets: &mut Widgets,
    state: &mut InputState,
    key: Key,
    phase: Phase,
) -> Option<WidgetMessage> {
    let event = Input::Key { key, phase };
    let route = state.apply(scene, event);
    widgets.dispatch(scene, event, route, None, 1.).unwrap()
}

#[test]
fn dropdown_cancels_without_selection_and_commits_through_shared_radio_state() {
    let (mut scene, mut widgets, root, menu) = fixture(true);
    let first = widgets.control_node(FIRST).unwrap();
    let last = widgets.control_node(LAST).unwrap();
    let mut state = InputState::default();
    state.apply(&mut scene, Input::WindowFocused { focused: true });
    scene.set_focus(Some(root)).unwrap();
    key(
        &mut scene,
        &mut widgets,
        &mut state,
        Key::Down,
        Phase::Pressed,
    );
    assert_eq!(scene.modal_root(), Some(menu));
    assert_eq!(scene.focus(), Some(first));
    assert!(
        scene.widget_spec(first).unwrap().bounds.top < scene.widget_spec(last).unwrap().bounds.top
    );
    key(
        &mut scene,
        &mut widgets,
        &mut state,
        Key::Down,
        Phase::Pressed,
    );
    assert_eq!(scene.focus(), Some(last));
    assert!(matches!(
        key(
            &mut scene,
            &mut widgets,
            &mut state,
            Key::Escape,
            Phase::Pressed
        ),
        Some(WidgetMessage::OverlayDismissed { .. })
    ));
    assert_eq!(scene.focus(), Some(root));
    assert!(widgets.state(FIRST).unwrap().kind.choice().unwrap().1);
    assert!(matches!(&widgets.by_node[&root], Widget::Control { label, .. } if label == "PNG"));

    key(
        &mut scene,
        &mut widgets,
        &mut state,
        Key::Down,
        Phase::Pressed,
    );
    key(
        &mut scene,
        &mut widgets,
        &mut state,
        Key::Tab(FocusDirection::Forward),
        Phase::Pressed,
    );
    assert_eq!(scene.focus(), Some(last));
    key(
        &mut scene,
        &mut widgets,
        &mut state,
        Key::Enter,
        Phase::Pressed,
    );
    let Some(WidgetMessage::Control(event)) = key(
        &mut scene,
        &mut widgets,
        &mut state,
        Key::Enter,
        Phase::Released,
    ) else {
        panic!("no option committed")
    };
    assert_eq!(event.control, LAST);
    assert_eq!(
        event.change,
        ControlChange::Selected {
            previous: Some(FIRST)
        }
    );
    assert_eq!(scene.modal_root(), None);
    assert_eq!(scene.focus(), Some(root));
    assert!(matches!(&widgets.by_node[&root], Widget::Control { label, .. } if label == "WebP"));
}

#[test]
fn empty_or_fully_clipped_dropdown_never_acquires_a_modal_scope() {
    let (mut scene, mut widgets, _, _) = fixture(false);
    assert!(!widgets.state(ROOT).unwrap().enabled);
    assert!(
        widgets
            .perform(&mut scene, ROOT, ControlAction::Activate)
            .is_err()
    );
    assert_eq!(scene.modal_root(), None);
    let (mut scene, mut widgets, _, _) = fixture(true);
    scene.set_viewport(RectPx { bottom: 30, ..VIEW }).unwrap();
    assert_eq!(
        widgets
            .perform(&mut scene, ROOT, ControlAction::Activate)
            .unwrap()
            .change,
        ControlChange::Unchanged
    );
    assert_eq!(scene.modal_root(), None);
}

#[test]
fn open_dropdown_flips_and_rescales_without_losing_option_focus() {
    let (mut scene, mut widgets, root, menu) = fixture(true);
    scene
        .set_viewport(RectPx {
            bottom: 240,
            ..VIEW
        })
        .unwrap();
    widgets.reflow_overlays(&mut scene, 1.25).unwrap();
    scene.set_focus(Some(root)).unwrap();
    widgets
        .perform(&mut scene, ROOT, ControlAction::Activate)
        .unwrap();
    let first = widgets.control_node(FIRST).unwrap();
    assert_eq!(
        scene.widget_bounds(first),
        Some(RectPx {
            top: 30,
            bottom: 68,
            ..VIEW
        })
    );
    scene
        .set_bounds(
            root,
            RectPx {
                top: 190,
                bottom: 220,
                ..VIEW
            },
        )
        .unwrap();
    widgets.reflow_overlays(&mut scene, 2.).unwrap();
    assert_eq!(
        scene.widget_bounds(menu),
        Some(RectPx {
            top: 10,
            bottom: 190,
            ..VIEW
        })
    );
    assert_eq!(
        scene.widget_bounds(first),
        Some(RectPx {
            top: 10,
            bottom: 70,
            ..VIEW
        })
    );
    assert_eq!(scene.focus(), Some(first));
}

#[cfg(feature = "accessibility")]
#[test]
fn accesskit_uses_combo_and_menu_radio_semantics_and_shared_actions() {
    use accesskit::{Action, ActionRequest, NodeId as AxId, Role, TreeId};
    let (mut scene, mut widgets, root, _) = fixture(true);
    let root = AxId(root.a11y_number());
    let last = AxId(widgets.control_node(LAST).unwrap().a11y_number());
    let click = |target_node| ActionRequest {
        action: Action::Click,
        target_node,
        target_tree: TreeId::ROOT,
        data: None,
    };
    let tree = widgets.ax_project(&mut scene, "Example", VIEW, 1.);
    let node = &tree.nodes.iter().find(|(id, _)| *id == root).unwrap().1;
    assert_eq!(node.role(), Role::ComboBox);
    assert_eq!(node.label(), Some("Format"));
    assert_eq!(node.value(), Some("PNG"));
    assert!(widgets.ax_action(&mut scene, click(root), 1.).is_some());
    let tree = widgets.ax_project(&mut scene, "Example", VIEW, 1.);
    assert_eq!(
        tree.nodes
            .iter()
            .find(|(id, _)| *id == last)
            .unwrap()
            .1
            .role(),
        Role::MenuItemRadio
    );
    assert!(widgets.ax_action(&mut scene, click(last), 1.).is_some());
    assert_eq!(scene.modal_root(), None);
    let tree = widgets.ax_project(&mut scene, "Example", VIEW, 1.);
    assert_eq!(
        tree.nodes
            .iter()
            .find(|(id, _)| *id == root)
            .unwrap()
            .1
            .value(),
        Some("WebP")
    );
}
