use super::*;
use crate::input::InputState;
use crate::raster::{ExtentPx, Pixel};
use crate::scene::{FocusDirection, NodeSpec};
use crate::widgets::{Theme, Widget};
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};

const VIEW: RectPx = RectPx {
    left: 0,
    top: 0,
    right: 18,
    bottom: 12,
};
const INK: Rgba = Rgba {
    red: 213,
    green: 27,
    blue: 90,
    alpha: 255,
};
const AREA: RectPx = RectPx {
    left: 2,
    top: 2,
    right: 12,
    bottom: 10,
};

#[derive(Default)]
struct Probe(Vec<CustomEvent>);

impl CustomWidget for Probe {
    fn paint(&self, paint: &mut CustomPaint<'_, '_>) {
        // Intentionally overdraw; paint may not escape the damage/ancestor clip.
        paint.fill(VIEW, INK);
    }

    fn event(&mut self, event: CustomEvent) -> CustomResponse {
        self.0.push(event);
        CustomResponse::Changed
    }
}

fn node(scene: &mut Scene, bounds: RectPx, parent: Option<NodeId>, interactive: bool) -> NodeId {
    scene
        .insert(NodeSpec {
            parent,
            bounds,
            visible: true,
            hit_testable: interactive,
            focusable: interactive,
            fill: Rgba { alpha: 0, ..INK },
        })
        .unwrap()
}

fn send(
    widgets: &mut Widgets,
    scene: &mut Scene,
    input: &mut InputState,
    event: Input,
) -> Option<crate::widgets::WidgetMessage> {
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

fn primary(phase: Phase) -> Input {
    Input::PointerButton {
        button: PointerButton::Primary,
        phase,
    }
}

#[test]
fn cannot_paint_outside_damage_and_ancestor_clip() {
    let mut scene = Scene::new(VIEW).unwrap();
    let parent = node(&mut scene, AREA, None, false);
    let id = node(&mut scene, VIEW, Some(parent), false);
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    widgets
        .bind_custom(&mut scene, id, Probe::default())
        .unwrap();
    let damage = RectPx {
        left: 6,
        top: 0,
        right: 16,
        bottom: 6,
    };
    let paint = *scene.paint_commands().find(|x| x.node == id).unwrap();
    let mut pixels = [Pixel::TRANSPARENT; 18 * 12];
    let mut canvas = Canvas::new(
        &mut pixels,
        ExtentPx {
            width: 18,
            height: 12,
        },
        18,
    )
    .unwrap();
    widgets
        .paint(
            &paint,
            damage.intersect(paint.bounds).unwrap(),
            1.,
            &mut canvas,
            &mut TextPainter::new(),
            false,
        )
        .unwrap();
    for y in 0..12 {
        for x in 0..18 {
            let expected = if (6..12).contains(&x) && (2..6).contains(&y) {
                Pixel::from_straight(INK)
            } else {
                Pixel::TRANSPARENT
            };
            assert_eq!(pixels[y * 18 + x], expected, "at {x},{y}");
        }
    }
}

#[test]
fn routes_drag_outside_and_suppresses_release_after_capture_epoch_changes() {
    let mut scene = Scene::new(VIEW).unwrap();
    let id = node(&mut scene, AREA, None, true);
    let other = node(&mut scene, RectPx { left: 12, ..VIEW }, None, true);
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    widgets
        .bind_custom(&mut scene, id, Probe::default())
        .unwrap();
    let mut input = InputState::default();
    let inside = Input::PointerMoved {
        position: PointPx { x: 5, y: 6 },
    };
    let outside = Input::PointerMoved {
        position: PointPx { x: 17, y: 6 },
    };
    for event in [
        Input::WindowFocused { focused: true },
        inside,
        primary(Phase::Pressed),
        outside,
        primary(Phase::Released),
    ] {
        send(&mut widgets, &mut scene, &mut input, event);
    }
    let log = &widgets.custom_widget::<Probe>(&scene, id).unwrap().0;
    assert!(log.contains(&CustomEvent::PointerExited));
    assert!(
        log.iter().any(
            |e| matches!(e, CustomEvent::Input(c) if c.input == outside && c.captured && !c.hit)
        )
    );
    assert!(log.iter().any(|e| matches!(e, CustomEvent::Input(c) if c.input == primary(Phase::Released) && c.captured && !c.hit)));
    assert!(!log.contains(&CustomEvent::CaptureLost));

    for event in [inside, primary(Phase::Pressed)] {
        send(&mut widgets, &mut scene, &mut input, event);
    }
    // Reacquiring the same NodeId is not proof of the same gesture.
    scene.set_capture(None).unwrap();
    scene.set_capture(Some(id)).unwrap();
    scene.set_focus(Some(other)).unwrap();
    scene.set_focus(Some(id)).unwrap();
    send(
        &mut widgets,
        &mut scene,
        &mut input,
        primary(Phase::Released),
    );
    let log = &widgets.custom_widget::<Probe>(&scene, id).unwrap().0;
    assert!(log.ends_with(&[CustomEvent::FocusLost, CustomEvent::CaptureLost]));
    assert_eq!(
        log.iter()
            .filter(|e| matches!(e, CustomEvent::Input(c) if c.input == primary(Phase::Released)))
            .count(),
        1
    );

    send(
        &mut widgets,
        &mut scene,
        &mut input,
        Input::Key {
            key: Key::Tab(FocusDirection::Forward),
            phase: Phase::Pressed,
        },
    );
    assert_eq!(scene.focus(), Some(other));
    assert_eq!(
        widgets.custom_widget::<Probe>(&scene, id).unwrap().0.last(),
        Some(&CustomEvent::FocusLost)
    );
}

#[test]
fn binding_and_mutation_validate_live_scene_and_unique_ownership() {
    fn keeps_thread_traits<T: Send + Sync>() {}
    keeps_thread_traits::<Widgets>();
    struct Drops(Arc<AtomicU32>);
    impl CustomWidget for Drops {
        fn paint(&self, _: &mut CustomPaint<'_, '_>) {}
    }
    impl Drop for Drops {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }
    let mut scene = Scene::new(VIEW).unwrap();
    let mut foreign = Scene::new(VIEW).unwrap();
    let id = node(&mut scene, AREA, None, true);
    let bad = node(&mut foreign, AREA, None, true);
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let drops = Arc::new(AtomicU32::new(0));
    widgets
        .bind_custom(&mut scene, id, Drops(drops.clone()))
        .unwrap();
    assert!(
        matches!(widgets.bind_custom(&mut scene, bad, Probe::default()), Err(WidgetError::UnknownNode { node }) if node == bad)
    );
    assert!(
        matches!(widgets.bind_custom(&mut scene, id, Probe::default()), Err(WidgetError::DuplicateNode { node }) if node == id)
    );
    assert!(
        matches!(widgets.bind(&scene, id, Widget::Separator), Err(WidgetError::DuplicateNode { node }) if node == id)
    );
    assert!(widgets.custom_widget::<Drops>(&foreign, id).is_none());
    assert!(
        widgets
            .edit_custom::<Probe, _>(&mut scene, id, |_| panic!("wrong type"))
            .is_none()
    );
    scene.take_damage();
    assert_eq!(
        widgets.edit_custom::<Drops, _>(&mut scene, id, |_| 73),
        Some(73)
    );
    assert_eq!(scene.take_damage(), Some(AREA));
    widgets.focus_widget(&mut scene, Some(id)).unwrap();
    assert_eq!(scene.focus(), Some(id));
    scene.remove(id).unwrap();
    assert!(widgets.custom_widget::<Drops>(&scene, id).is_none());
    widgets.reconcile_input_owners(&mut scene);
    assert_eq!(drops.load(Ordering::Relaxed), 1);
}

#[test]
fn a_custom_hit_hole_does_not_block_the_button_below() {
    use crate::controls::{ButtonStyle, ControlChange, ControlId, ControlKind, ControlSpec};
    use crate::widgets::WidgetMessage;

    struct LeftOnly;
    impl CustomWidget for LeftOnly {
        fn paint(&self, _: &mut CustomPaint<'_, '_>) {}
        fn hit_test(&self, point: PointPx, bounds: RectPx, _: f64) -> bool {
            point.x < bounds.left + 4
        }
    }

    let mut scene = Scene::new(VIEW).unwrap();
    let back = node(&mut scene, AREA, None, true);
    let front = node(&mut scene, AREA, None, true);
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    widgets
        .bind_managed(
            &scene,
            back,
            Widget::Control {
                id: ControlId(1),
                label: "Underneath".into(),
                skin: None,
                spec: ControlSpec {
                    enabled: true,
                    kind: ControlKind::Button(ButtonStyle::Primary),
                },
            },
        )
        .unwrap();
    widgets.bind_custom(&mut scene, front, LeftOnly).unwrap();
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
            position: PointPx { x: 8, y: 6 },
        },
    );
    assert_eq!(scene.hit_test(PointPx { x: 8, y: 6 }), Some(front));
    send(
        &mut widgets,
        &mut scene,
        &mut input,
        primary(Phase::Pressed),
    );
    assert_eq!(scene.capture_owner(), Some(back));
    assert!(
        matches!(send(&mut widgets, &mut scene, &mut input, primary(Phase::Released)),
        Some(WidgetMessage::Control(event)) if event.node == back && event.change == ControlChange::Activated)
    );

    send(
        &mut widgets,
        &mut scene,
        &mut input,
        Input::PointerMoved {
            position: PointPx { x: 3, y: 6 },
        },
    );
    send(
        &mut widgets,
        &mut scene,
        &mut input,
        primary(Phase::Pressed),
    );
    assert_eq!(scene.capture_owner(), Some(front));
    assert!(
        send(
            &mut widgets,
            &mut scene,
            &mut input,
            primary(Phase::Released)
        )
        .is_none()
    );
}

#[test]
fn wheel_only_bubbles_when_the_custom_primitive_ignores_it() {
    use crate::layout::{LayoutNode, LogicalSize, MeasuredLayout};
    use crate::widgets::ScrollArea;

    struct Wheel(bool);
    impl CustomWidget for Wheel {
        fn paint(&self, _: &mut CustomPaint<'_, '_>) {}
        fn event(&mut self, event: CustomEvent) -> CustomResponse {
            if self.0
                && matches!(
                    event,
                    CustomEvent::Input(CustomInput {
                        input: Input::Scroll { .. },
                        ..
                    })
                )
            {
                CustomResponse::Handled
            } else {
                CustomResponse::Ignored
            }
        }
    }
    let view = RectPx {
        right: 140,
        bottom: 100,
        ..VIEW
    };
    let mut scene = Scene::new(view).unwrap();
    let pane = node(&mut scene, view, None, true);
    let clip = node(&mut scene, view, Some(pane), false);
    let child = node(&mut scene, view, Some(clip), true);
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let layout = MeasuredLayout::measure(&LayoutNode::Leaf {
        node: child,
        preferred: LogicalSize {
            width: 100,
            height: 280,
        },
    })
    .unwrap();
    widgets
        .bind_managed(
            &scene,
            pane,
            Widget::ScrollArea(Box::new(ScrollArea::new(clip, layout))),
        )
        .unwrap();
    widgets.bind_custom(&mut scene, child, Wheel(true)).unwrap();
    widgets.reflow_scroll_areas(&mut scene, 1.).unwrap();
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
            position: PointPx { x: 25, y: 25 },
        },
    );
    let scroll = Input::Scroll {
        delta_x_px: 0,
        delta_y_px: 11,
    };
    let top = scene.widget_bounds(child).unwrap().top;
    send(&mut widgets, &mut scene, &mut input, scroll);
    widgets.reflow_scroll_areas(&mut scene, 1.).unwrap();
    assert_eq!(scene.widget_bounds(child).unwrap().top, top);
    widgets
        .edit_custom::<Wheel, _>(&mut scene, child, |wheel| wheel.0 = false)
        .unwrap();
    send(&mut widgets, &mut scene, &mut input, scroll);
    widgets.reflow_scroll_areas(&mut scene, 1.).unwrap();
    assert_eq!(scene.widget_bounds(child).unwrap().top, top - 11);
}

#[cfg(feature = "accessibility")]
#[test]
fn ax_revalidates_live_scope_and_semantics_before_dispatch() {
    use accesskit::{Action, ActionRequest, NodeId as AxId, Role, TreeId};

    struct Accessible {
        valid: bool,
        calls: u8,
    }
    impl CustomWidget for Accessible {
        fn paint(&self, _: &mut CustomPaint<'_, '_>) {}
        fn event(&mut self, event: CustomEvent) -> CustomResponse {
            if event == CustomEvent::Accessibility(CustomAction::Activate) {
                self.calls += 1;
                return CustomResponse::Emit {
                    code: 71,
                    changed: true,
                };
            }
            CustomResponse::Ignored
        }
        fn accessibility(&self) -> Option<CustomAccessibility<'_>> {
            Some(CustomAccessibility {
                name: if self.valid { "Trigger" } else { "\n" },
                role: CustomRole::Button,
            })
        }
    }

    let mut scene = Scene::new(VIEW).unwrap();
    let button = node(&mut scene, AREA, None, true);
    let modal = node(&mut scene, VIEW, None, false);
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    widgets
        .bind_custom(
            &mut scene,
            button,
            Accessible {
                valid: true,
                calls: 0,
            },
        )
        .unwrap();
    let id = AxId(button.a11y_number());
    let click = |widgets: &mut Widgets, scene: &mut Scene| {
        widgets.ax_action(
            scene,
            ActionRequest {
                action: Action::Click,
                target_node: id,
                target_tree: TreeId::ROOT,
                data: None,
            },
            1.,
        )
    };
    let ax = |widgets: &Widgets, scene: &mut Scene| {
        widgets
            .ax_project(scene, "Test", VIEW, 1.)
            .nodes
            .into_iter()
            .find(|(node, _)| *node == id)
            .map(|(_, node)| node)
    };
    assert!(
        ax(&widgets, &mut scene)
            .unwrap()
            .supports_action(Action::Click)
    );
    assert_eq!(
        click(&mut widgets, &mut scene),
        Some(WidgetMessage::Custom {
            node: button,
            code: 71
        })
    );
    scene.set_modal(Some(modal)).unwrap();
    assert!(ax(&widgets, &mut scene).is_none());
    assert_eq!(click(&mut widgets, &mut scene), None);
    scene.set_modal(None).unwrap();
    scene.set_visible(button, false).unwrap();
    click(&mut widgets, &mut scene);
    scene.set_visible(button, true).unwrap();
    widgets
        .edit_custom::<Accessible, _>(&mut scene, button, |c| c.valid = false)
        .unwrap();
    let fallback = ax(&widgets, &mut scene).unwrap();
    assert_eq!(fallback.role(), Role::GenericContainer);
    assert!(!fallback.supports_action(Action::Click));
    click(&mut widgets, &mut scene);
    assert_eq!(
        widgets
            .custom_widget::<Accessible>(&scene, button)
            .unwrap()
            .calls,
        1
    );
    scene.remove(button).unwrap();
    click(&mut widgets, &mut scene);
    assert!(ax(&widgets, &mut scene).is_none());
}
