use super::presentation::arrange_frame;
use super::*;
use crate::{
    layout::{LayoutNode, LogicalSize},
    scene::{NodeId, NodeSpec},
    widgets::{ScrollArea, Theme, Widget},
};

mod regressions;

fn extent(width: u32) -> ExtentPx {
    ExtentPx { width, height: 80 }
}

fn scroll_flow_window() -> (WidgetWindow, [NodeId; 3]) {
    let viewport = extent(45).bounds().unwrap();
    let blank = RectPx {
        right: 0,
        bottom: 0,
        ..viewport
    };
    let mut scene = Scene::new(viewport).unwrap();
    let mut insert = |parent, interactive| {
        scene
            .insert(NodeSpec {
                parent,
                bounds: blank,
                fill: Rgba {
                    red: 0,
                    green: 0,
                    blue: 0,
                    alpha: 0,
                },
                visible: true,
                hit_testable: interactive,
                focusable: interactive,
            })
            .unwrap()
    };
    let spacer = insert(None, false);
    let scroll = insert(None, true);
    let clip = insert(Some(scroll), false);
    let child = insert(Some(clip), true);
    let leaf = |node| LayoutNode::Leaf {
        node,
        preferred: LogicalSize {
            width: 40,
            height: 25,
        },
    };
    let layout = MeasuredLayout::measure(&LayoutNode::Flow {
        children: &[leaf(spacer), leaf(scroll)],
        column_gap: 4,
        row_gap: 4,
    })
    .unwrap();
    let inner = MeasuredLayout::measure(&leaf(child)).unwrap();
    let theme = Theme::default();
    let mut widgets = Widgets::new(theme).unwrap();
    widgets
        .bind(
            &scene,
            scroll,
            Widget::ScrollArea(Box::new(ScrollArea::new(clip, inner))),
        )
        .unwrap();
    (
        WidgetWindow {
            view: SceneWindow {
                options: WindowOptions::default(),
                scene,
                layout: Some(layout),
                background: theme.workspace,
            },
            widgets,
        },
        [spacer, scroll, child],
    )
}

fn resize(
    panel: &mut Panel,
    arrangement: &mut Option<(ExtentPx, Scale)>,
    width: u32,
) -> Result<(), SceneAppError> {
    let next = extent(width);
    arrange_frame(
        &mut panel.model,
        arrangement,
        panel.widgets.as_mut(),
        next,
        next.bounds().unwrap(),
        1.,
    )
}

#[test]
fn reflow_preserves_focus_and_capture_in_a_scroll_area_that_moves_to_another_row() {
    let (window, [_, _, child]) = scroll_flow_window();
    let mut panel = widget_panel(window).unwrap();
    let mut arrangement = None;
    resize(&mut panel, &mut arrangement, 45).unwrap();
    let before = panel.model.scene.widget_clip(child).unwrap();
    panel.model.scene.set_focus(Some(child)).unwrap();
    panel.model.scene.set_capture(Some(child)).unwrap();
    resize(&mut panel, &mut arrangement, 90).unwrap();
    let after = panel.model.scene.widget_clip(child).unwrap();
    assert!(before.intersect(after).is_none());
    assert_eq!(panel.model.scene.focus(), Some(child));
    assert_eq!(panel.model.scene.capture_owner(), Some(child));

    let tiny = ExtentPx {
        width: 45,
        height: 1,
    };
    arrange_frame(
        &mut panel.model,
        &mut arrangement,
        panel.widgets.as_mut(),
        tiny,
        tiny.bounds().unwrap(),
        1.,
    )
    .unwrap();
    assert!(panel.model.scene.widget_clip(child).is_none());
    assert_eq!(panel.model.scene.focus(), None);
    assert_eq!(panel.model.scene.capture_owner(), None);
}

#[test]
fn removing_an_outer_or_inner_leaf_leaves_an_empty_slot_after_resize() {
    let (window, [spacer, scroll, child]) = scroll_flow_window();
    let mut panel = widget_panel(window).unwrap();
    let mut arrangement = None;
    resize(&mut panel, &mut arrangement, 45).unwrap();
    panel.model.scene.set_focus(Some(child)).unwrap();
    panel.model.scene.remove(child).unwrap();
    resize(&mut panel, &mut arrangement, 90).expect("removing a scroll leaf must not abort resize");
    assert_eq!(panel.model.scene.focus(), None);
    assert!(panel.model.scene.widget_clip(child).is_none());

    panel.model.scene.remove(spacer).unwrap();
    resize(&mut panel, &mut arrangement, 45).expect("removing an outer leaf must not abort resize");
    assert!(panel.model.scene.widget_clip(spacer).is_none());
    assert!(
        panel.model.scene.widget_clip(scroll).unwrap().top > 0,
        "the vacant slot remains measured"
    );
}

#[test]
fn initial_widget_window_rejects_a_foreign_layout_before_arranging() {
    let (mut window, _) = scroll_flow_window();
    let (other, [foreign, _, _]) = scroll_flow_window();
    window.view.layout = other.view.layout;
    assert!(
        matches!(widget_panel(window), Err(WidgetError::Scene(SceneError::UnknownNode { node })) if node == foreign)
    );
}

#[test]
fn preflight_rejects_an_outer_layout_claiming_a_scroll_owned_leaf() {
    let (mut window, [_, _, child]) = scroll_flow_window();
    window.view.layout = Some(
        MeasuredLayout::measure(&LayoutNode::Leaf {
            node: child,
            preferred: LogicalSize {
                width: 20,
                height: 20,
            },
        })
        .unwrap(),
    );
    assert!(matches!(window.validate(), Err(WidgetError::DuplicateNode { node }) if node == child));
}

#[test]
fn preflight_checks_split_identity_and_axis_before_arranging() {
    use crate::{
        layout::{SplitPosition, StripAxis},
        widgets::Splitter,
    };
    let size = extent(240);
    let bounds = size.bounds().unwrap();
    let build = |mode| {
        let theme = Theme::default();
        let mut scene = Scene::new(bounds).unwrap();
        let mut add = |parent, input| {
            scene
                .insert(NodeSpec {
                    parent,
                    bounds,
                    visible: true,
                    hit_testable: input,
                    focusable: input,
                    fill: Rgba {
                        red: 0,
                        green: 0,
                        blue: 0,
                        alpha: 0,
                    },
                })
                .unwrap()
        };
        let root = add(None, false);
        let [left, grip, right] = [false, true, false].map(|input| add(Some(root), input));
        let leaf = |node, width| LayoutNode::Leaf {
            node,
            preferred: LogicalSize { width, height: 16 },
        };
        let position = SplitPosition::new(5000).unwrap();
        let split = MeasuredLayout::measure(&LayoutNode::Split {
            axis: StripAxis::Horizontal,
            position: &position,
            minimum: [12, 12],
            children: &[leaf(left, 50), leaf(grip, 8), leaf(right, 50)],
        })
        .unwrap();
        let divider = match mode {
            0 => Splitter::new(
                root,
                StripAxis::Horizontal,
                SplitPosition::new(5000).unwrap(),
            ),
            1 => Splitter::new(root, StripAxis::Vertical, position),
            _ => Splitter::for_layout(root, grip, &split).unwrap(),
        };
        let mut widgets = Widgets::new(theme).unwrap();
        if mode == 2 {
            let wrong = add(Some(root), true);
            assert!(
                matches!(widgets.bind_managed(&scene, wrong, Widget::Splitter(Splitter::for_layout(root, grip, &split).unwrap())), Err(WidgetError::InvalidSplitter { node }) if node == wrong)
            );
            scene.remove(wrong).unwrap();
        }
        widgets
            .bind_managed(&scene, grip, Widget::Splitter(divider))
            .unwrap();
        let window = WidgetWindow {
            view: SceneWindow {
                options: WindowOptions::default(),
                scene,
                layout: Some(split),
                background: theme.workspace,
            },
            widgets,
        };
        (window, left, grip)
    };
    for mode in [0, 1] {
        let (window, _, grip) = build(mode);
        assert!(
            matches!(window.validate(), Err(WidgetError::InvalidSplitter { node }) if node == grip)
        );
    }
    let (mut missing_layout, _, grip) = build(2);
    missing_layout.view.layout = None;
    assert!(
        matches!(missing_layout.validate(), Err(WidgetError::InvalidSplitter { node }) if node == grip)
    );
    let (window, left, grip) = build(2);
    let mut panel = widget_panel(window).unwrap();
    let mut arrangement = None;
    let arrange = |panel: &mut Panel, arrangement: &mut _| {
        arrange_frame(
            &mut panel.model,
            arrangement,
            panel.widgets.as_mut(),
            size,
            bounds,
            1.25,
        )
        .unwrap();
    };
    arrange(&mut panel, &mut arrangement);
    let old = panel.model.scene.widget_bounds(left).unwrap();
    panel
        .apply_input(Input::WindowFocused { focused: true })
        .unwrap();
    panel.model.scene.set_focus(Some(grip)).unwrap();
    panel
        .apply_input(Input::Key {
            key: Key::Right,
            phase: Phase::Pressed,
        })
        .unwrap();
    assert!(
        matches!(panel.widgets.as_mut().unwrap().pending.take(), Some(WidgetMessage::SplitChanged { node, .. }) if node == grip)
    );
    arrange(&mut panel, &mut arrangement);
    assert!(panel.model.scene.widget_bounds(left).unwrap().right > old.right);

    let grip_bounds = panel.model.scene.widget_bounds(grip).unwrap();
    let moved = |x| Input::PointerMoved {
        position: PointPx { x, y: 12 },
    };
    let pointer = |phase| Input::PointerButton {
        button: PointerButton::Primary,
        phase,
    };
    panel.apply_input(moved(grip_bounds.left + 2)).unwrap();
    panel.apply_input(pointer(Phase::Pressed)).unwrap();
    assert_eq!(panel.model.scene.capture_owner(), Some(grip));
    panel.model.scene.set_capture(None).unwrap();
    panel.model.scene.set_capture(Some(grip)).unwrap();
    panel.apply_input(moved(grip_bounds.left + 22)).unwrap();
    assert!(panel.widgets.as_mut().unwrap().pending.take().is_none());
    panel.apply_input(pointer(Phase::Released)).unwrap();
    panel.apply_input(moved(grip_bounds.left + 2)).unwrap();
    panel.apply_input(pointer(Phase::Pressed)).unwrap();
    panel.apply_input(moved(grip_bounds.left + 22)).unwrap();
    assert!(
        matches!(panel.widgets.as_mut().unwrap().pending.take(), Some(WidgetMessage::SplitChanged { node, .. }) if node == grip)
    );
}

#[test]
fn disabled_controls_never_own_default_widget_input_focus_or_capture() {
    use crate::{
        controls::{ButtonStyle, ControlAction, ControlId, ControlKind, ControlSpec},
        scene::FocusDirection,
    };
    let theme = Theme::default();
    let mut scene = Scene::new(extent(90).bounds().unwrap()).unwrap();
    let mut widgets = Widgets::new(theme).unwrap();
    let [first, second] = [false, true].map(|enabled| {
        let left = if enabled { 45 } else { 0 };
        let node = scene
            .insert(NodeSpec {
                parent: None,
                bounds: RectPx {
                    left,
                    top: 0,
                    right: left + 40,
                    bottom: 40,
                },
                fill: Rgba {
                    red: 0,
                    green: 0,
                    blue: 0,
                    alpha: 0,
                },
                visible: true,
                hit_testable: true,
                focusable: true,
            })
            .unwrap();
        widgets
            .bind(
                &scene,
                node,
                Widget::Control {
                    id: ControlId(u32::from(enabled) + 1),
                    spec: ControlSpec {
                        enabled,
                        kind: ControlKind::Button(ButtonStyle::Secondary),
                    },
                    label: "Action".into(),
                    skin: None,
                },
            )
            .unwrap();
        node
    });
    let mut panel = widget_panel(WidgetWindow {
        view: SceneWindow {
            options: WindowOptions::default(),
            scene,
            layout: None,
            background: theme.workspace,
        },
        widgets,
    })
    .unwrap();
    panel
        .apply_input(Input::WindowFocused { focused: true })
        .unwrap();
    let tab = Input::Key {
        key: Key::Tab(FocusDirection::Forward),
        phase: Phase::Pressed,
    };
    panel.apply_input(tab).unwrap();
    assert_eq!(
        panel.model.scene.focus(),
        Some(second),
        "Tab skips an initially disabled control"
    );
    panel
        .apply_input(Input::PointerMoved {
            position: PointPx { x: 15, y: 15 },
        })
        .unwrap();
    let click = |phase| Input::PointerButton {
        button: PointerButton::Primary,
        phase,
    };
    panel.apply_input(click(Phase::Pressed)).unwrap();
    assert_eq!(panel.model.scene.focus(), Some(second));
    assert_eq!(panel.model.scene.capture_owner(), None);
    panel.apply_input(click(Phase::Released)).unwrap();

    let change = |panel: &mut Panel, enabled| {
        panel
            .widgets
            .as_mut()
            .unwrap()
            .widgets
            .perform(
                &mut panel.model.scene,
                ControlId(1),
                ControlAction::SetEnabled(enabled),
            )
            .unwrap()
    };
    change(&mut panel, true);
    panel.apply_input(click(Phase::Pressed)).unwrap();
    assert_eq!(panel.model.scene.focus(), Some(first));
    assert_eq!(panel.model.scene.capture_owner(), Some(first));
    change(&mut panel, false);
    assert_eq!(panel.model.scene.focus(), None);
    assert_eq!(panel.model.scene.capture_owner(), None);
    change(&mut panel, true);
    panel.apply_input(click(Phase::Released)).unwrap();
    assert!(
        panel.widgets.as_ref().unwrap().pending.is_none(),
        "no stale activation after re-enabling"
    );
}

#[cfg(feature = "accessibility")]
#[test]
fn tracked_split_uses_the_measured_region_and_one_relative_action_policy() {
    use crate::{
        layout::{SplitPosition, StripAxis},
        widgets::Splitter,
    };
    use accesskit::{Action, ActionRequest, NodeId as AxId, TreeId};
    let size = extent(200);
    let view = size.bounds().unwrap();
    let mut scene = Scene::new(view).unwrap();
    let mut add = |parent, bounds, input| {
        scene
            .insert(NodeSpec {
                parent,
                bounds,
                hit_testable: input,
                focusable: input,
                visible: true,
                fill: Rgba {
                    red: 0,
                    green: 0,
                    blue: 0,
                    alpha: 0,
                },
            })
            .unwrap()
    };
    let container = add(None, RectPx { right: 400, ..view }, false);
    let [left, grip, right] = [false, true, false].map(|input| add(Some(container), view, input));
    let leaf = |node, width| LayoutNode::Leaf {
        node,
        preferred: LogicalSize { width, height: 80 },
    };
    let position = SplitPosition::new(5000).unwrap();
    let layout = MeasuredLayout::measure(&LayoutNode::Split {
        axis: StripAxis::Horizontal,
        position: &position,
        children: &[leaf(left, 90), leaf(grip, 8), leaf(right, 90)],
        minimum: [40, 30],
    })
    .unwrap();
    let theme = Theme::default();
    let mut widgets = Widgets::new(theme).unwrap();
    widgets
        .bind_managed(
            &scene,
            grip,
            Widget::Splitter(Splitter::for_layout(container, grip, &layout).unwrap()),
        )
        .unwrap();
    let mut panel = widget_panel(WidgetWindow {
        view: SceneWindow {
            options: WindowOptions::default(),
            scene,
            layout: Some(layout),
            background: theme.workspace,
        },
        widgets,
    })
    .unwrap();
    let mut arrangement = None;
    let arrange = |panel: &mut Panel, arrangement: &mut _| {
        arrange_frame(
            &mut panel.model,
            arrangement,
            panel.widgets.as_mut(),
            size,
            view,
            1.,
        )
        .unwrap();
    };
    arrange(&mut panel, &mut arrangement);
    panel
        .apply_input(Input::WindowFocused { focused: true })
        .unwrap();
    let x = panel.model.scene.widget_bounds(grip).unwrap().left + 2;
    let moved = |x| Input::PointerMoved {
        position: PointPx { x, y: 10 },
    };
    panel.apply_input(moved(x)).unwrap();
    panel
        .apply_input(Input::PointerButton {
            button: PointerButton::Primary,
            phase: Phase::Pressed,
        })
        .unwrap();
    let left_before = panel.model.scene.widget_bounds(left).unwrap().right;
    panel.apply_input(moved(x + 1)).unwrap();
    assert!(
        matches!(panel.widgets.as_mut().unwrap().pending.take(), Some(WidgetMessage::SplitChanged { node, .. }) if node == grip)
    );
    arrange(&mut panel, &mut arrangement);
    assert_eq!(
        panel.model.scene.widget_bounds(left).unwrap().right,
        left_before + 1
    );
    panel
        .apply_input(Input::PointerButton {
            button: PointerButton::Primary,
            phase: Phase::Released,
        })
        .unwrap();

    let reset = |panel: &mut Panel, arrangement: &mut _| {
        position.set_basis_points(1000).unwrap();
        arrange(panel, arrangement);
        assert_eq!(panel.model.scene.widget_bounds(left).unwrap().right, 40);
    };
    reset(&mut panel, &mut arrangement);
    let state = panel.widgets.as_mut().unwrap();
    let projected = state
        .widgets
        .ax_project(&mut panel.model.scene, "Split", view, 1.)
        .nodes
        .into_iter()
        .find(|(id, _)| *id == AxId(grip.a11y_number()))
        .unwrap()
        .1;
    assert_eq!(projected.numeric_value(), Some(2083.));
    assert!(!projected.supports_action(Action::Decrement));
    assert_eq!(
        state.widgets.ax_action(
            &mut panel.model.scene,
            ActionRequest {
                action: Action::Decrement,
                target_node: AxId(grip.a11y_number()),
                target_tree: TreeId::ROOT,
                data: None
            },
            1.
        ),
        None
    );
    panel.model.scene.set_focus(Some(grip)).unwrap();
    panel
        .apply_input(Input::Key {
            key: Key::Left,
            phase: Phase::Pressed,
        })
        .unwrap();
    assert!(panel.widgets.as_mut().unwrap().pending.is_none());
    assert_eq!(position.basis_points(), 1000);
    panel.model.scene.set_focus(Some(grip)).unwrap();
    panel
        .apply_input(Input::Key {
            key: Key::Right,
            phase: Phase::Pressed,
        })
        .unwrap();
    let keyboard = panel.widgets.as_mut().unwrap().pending.take();
    assert!(matches!(keyboard, Some(WidgetMessage::SplitChanged { node, .. }) if node == grip));
    arrange(&mut panel, &mut arrangement);
    let edge = panel.model.scene.widget_bounds(left).unwrap().right;
    assert!(edge > 40);
    reset(&mut panel, &mut arrangement);
    let ax = panel.widgets.as_mut().unwrap().widgets.ax_action(
        &mut panel.model.scene,
        ActionRequest {
            action: Action::Increment,
            target_node: AxId(grip.a11y_number()),
            target_tree: TreeId::ROOT,
            data: None,
        },
        1.,
    );
    assert_eq!(keyboard, ax);
    arrange(&mut panel, &mut arrangement);
    assert_eq!(panel.model.scene.widget_bounds(left).unwrap().right, edge);
}

fn inset_split(inset: u32, divider: u32, share: u16) -> (Panel, NodeId) {
    inset_split_with_minimum(inset, divider, share, [0, 0])
}

fn inset_split_with_minimum(
    inset: u32,
    divider: u32,
    share: u16,
    minimum: [u32; 2],
) -> (Panel, NodeId) {
    use crate::{
        layout::{SplitPosition, StripAxis},
        widgets::Splitter,
    };
    let view = extent(20_000).bounds().unwrap();
    let mut scene = Scene::new(view).unwrap();
    let mut add = |parent, input| {
        scene
            .insert(NodeSpec {
                parent,
                bounds: view,
                visible: true,
                hit_testable: input,
                focusable: input,
                fill: Rgba {
                    red: 0,
                    green: 0,
                    blue: 0,
                    alpha: 0,
                },
            })
            .unwrap()
    };
    let container = add(None, false);
    let [spacer, left, grip, right] =
        [false, false, true, false].map(|input| add(Some(container), input));
    let leaf = |node, width| LayoutNode::Leaf {
        node,
        preferred: LogicalSize { width, height: 30 },
    };
    let position = SplitPosition::new(share).unwrap();
    let layout = MeasuredLayout::measure(&LayoutNode::Strip {
        axis: StripAxis::Horizontal,
        stretch_child: 1,

        children: &[
            leaf(spacer, inset),
            LayoutNode::Split {
                axis: StripAxis::Horizontal,
                position: &position,
                children: &[leaf(left, 0), leaf(grip, divider), leaf(right, 0)],
                minimum,
            },
        ],
        gap: 0,
    })
    .unwrap();
    let theme = Theme::default();
    let mut widgets = Widgets::new(theme).unwrap();
    widgets
        .bind_managed(
            &scene,
            grip,
            Widget::Splitter(Splitter::for_layout(container, grip, &layout).unwrap()),
        )
        .unwrap();
    (
        widget_panel(WidgetWindow {
            view: SceneWindow {
                options: WindowOptions::default(),
                scene,
                layout: Some(layout),
                background: theme.workspace,
            },
            widgets,
        })
        .unwrap(),
        grip,
    )
}

fn arrange_split(
    panel: &mut Panel,
    arrangement: &mut Option<(ExtentPx, Scale)>,
    width: u32,
    scale: f64,
) {
    let size = extent(width);
    arrange_frame(
        &mut panel.model,
        arrangement,
        panel.widgets.as_mut(),
        size,
        size.bounds().unwrap(),
        scale,
    )
    .unwrap();
}

#[test]
fn fractional_split_drag_reaches_the_same_snapped_edge_as_arrangement() {
    let (mut panel, grip) = inset_split(1, 5, 4800);
    let mut arrangement = None;
    arrange_split(&mut panel, &mut arrangement, 160, 1.25);
    arrange_split(&mut panel, &mut arrangement, 133, 1.25);
    let edge = |panel: &Panel| panel.model.scene.widget_bounds(grip).unwrap().left;
    assert_eq!(edge(&panel), 61);
    panel
        .apply_input(Input::WindowFocused { focused: true })
        .unwrap();
    let move_to = |x| Input::PointerMoved {
        position: PointPx { x, y: 10 },
    };
    panel.apply_input(move_to(61)).unwrap();
    panel
        .apply_input(Input::PointerButton {
            button: PointerButton::Primary,
            phase: Phase::Pressed,
        })
        .unwrap();
    panel.apply_input(move_to(63)).unwrap();
    arrange_split(&mut panel, &mut arrangement, 133, 1.25);
    assert_eq!(edge(&panel), 63);
}

#[test]
fn a_split_smaller_than_a_relative_step_moves_to_the_next_reachable_edge() {
    let (mut panel, grip) = inset_split(0, 8, 5000);
    let mut arrangement = None;
    arrange_split(&mut panel, &mut arrangement, 16, 1.);
    let edge = |panel: &Panel| panel.model.scene.widget_bounds(grip).unwrap().left;
    assert_eq!(edge(&panel), 4);
    panel
        .apply_input(Input::WindowFocused { focused: true })
        .unwrap();
    panel.model.scene.set_focus(Some(grip)).unwrap();
    for next in 5..=8 {
        panel
            .apply_input(Input::Key {
                key: Key::Right,
                phase: Phase::Pressed,
            })
            .unwrap();
        arrange_split(&mut panel, &mut arrangement, 16, 1.);
        assert_eq!(edge(&panel), next);
    }
    #[cfg(feature = "accessibility")]
    {
        use accesskit::{Action, ActionRequest, NodeId as AxId, TreeId};
        let step = |panel: &mut Panel| {
            panel.widgets.as_mut().unwrap().widgets.ax_action(
                &mut panel.model.scene,
                ActionRequest {
                    action: Action::Decrement,
                    target_node: AxId(grip.a11y_number()),
                    target_tree: TreeId::ROOT,
                    data: None,
                },
                1.,
            )
        };
        for next in (0..8).rev() {
            assert!(step(&mut panel).is_some());
            arrange_split(&mut panel, &mut arrangement, 16, 1.);
            assert_eq!(edge(&panel), next);
        }
        assert_eq!(step(&mut panel), None);
    }
}

#[cfg(feature = "accessibility")]
#[test]
fn tracked_split_accessibility_projects_the_arranged_grip_not_a_pending_share() {
    use accesskit::{Action, ActionData, ActionRequest, NodeId as AxId, TreeId};
    let (mut panel, grip) = inset_split(0, 8, 5000);
    let mut arrangement = None;
    let target = AxId(grip.a11y_number());
    let arrangement_state = |panel: &mut Panel| {
        let scene = &mut panel.model.scene;
        let view = scene.widget_viewport();
        let (_, grip) = panel
            .widgets
            .as_mut()
            .unwrap()
            .widgets
            .ax_project(scene, "Split", view, 1.)
            .nodes
            .into_iter()
            .find(|(id, _)| *id == target)
            .unwrap();
        (
            grip.bounds().unwrap().x0,
            grip.numeric_value().unwrap(),
            grip.supports_action(Action::Increment),
        )
    };
    let action = |panel: &mut Panel, action, data| {
        panel.widgets.as_mut().unwrap().widgets.ax_action(
            &mut panel.model.scene,
            ActionRequest {
                action,
                target_node: target,
                target_tree: TreeId::ROOT,
                data,
            },
            1.,
        )
    };
    let set_end = |panel: &mut Panel| {
        action(
            panel,
            Action::SetValue,
            Some(ActionData::NumericValue(10_000.)),
        )
    };
    arrange_split(&mut panel, &mut arrangement, 16, 1.);
    assert!(set_end(&mut panel).is_some());
    assert_eq!(arrangement_state(&mut panel), (4., 5000., true));
    arrange_split(&mut panel, &mut arrangement, 16, 1.);
    assert_eq!(arrangement_state(&mut panel), (8., 10_000., false));
    assert!(action(&mut panel, Action::Decrement, None).is_some());
    arrange_split(&mut panel, &mut arrangement, 16, 1.);
    assert!(action(&mut panel, Action::Increment, None).is_some());
    arrange_split(&mut panel, &mut arrangement, 16, 1.);
    assert_eq!(arrangement_state(&mut panel), (8., 10_000., false));
    assert_eq!(set_end(&mut panel), None);
}

#[test]
fn subpixel_split_grip_stays_interactive_at_the_next_reachable_edge() {
    for pointer in [false, true] {
        let (mut panel, grip) = inset_split(0, 1, 0);
        let mut arrangement = None;
        arrange_split(&mut panel, &mut arrangement, 5, 0.5);
        panel
            .apply_input(Input::WindowFocused { focused: true })
            .unwrap();
        panel.model.scene.set_focus(Some(grip)).unwrap();
        assert_eq!(panel.model.scene.widget_bounds(grip).unwrap().left, 0);
        if pointer {
            let move_to = |x| Input::PointerMoved {
                position: PointPx { x, y: 3 },
            };
            panel.apply_input(move_to(0)).unwrap();
            panel
                .apply_input(Input::PointerButton {
                    button: PointerButton::Primary,
                    phase: Phase::Pressed,
                })
                .unwrap();
            panel.apply_input(move_to(1)).unwrap();
        } else {
            panel
                .apply_input(Input::Key {
                    key: Key::Right,
                    phase: Phase::Pressed,
                })
                .unwrap();
        }
        arrange_split(&mut panel, &mut arrangement, 5, 0.5);
        let bounds = panel.model.scene.widget_bounds(grip).unwrap();
        assert_eq!((bounds.left, bounds.right), (1, 2));
        assert_eq!(panel.model.scene.focus(), Some(grip));
        if pointer {
            assert_eq!(panel.model.scene.capture_owner(), Some(grip));
        }
    }
}

#[cfg(feature = "accessibility")]
#[test]
fn an_accessibility_step_keeps_a_subpixel_split_grip_projection() {
    use accesskit::{Action, ActionRequest, NodeId as AxId, TreeId};
    let (mut panel, grip) = inset_split(0, 1, 0);
    let mut arrangement = None;
    arrange_split(&mut panel, &mut arrangement, 5, 0.5);
    let target = AxId(grip.a11y_number());
    let request = ActionRequest {
        action: Action::Increment,
        target_node: target,
        target_tree: TreeId::ROOT,
        data: None,
    };
    assert!(
        panel
            .widgets
            .as_mut()
            .unwrap()
            .widgets
            .ax_action(&mut panel.model.scene, request, 0.5)
            .is_some()
    );
    arrange_split(&mut panel, &mut arrangement, 5, 0.5);
    let scene = &mut panel.model.scene;
    let view = scene.widget_viewport();
    let (_, grip) = panel
        .widgets
        .as_mut()
        .unwrap()
        .widgets
        .ax_project(scene, "Split", view, 0.5)
        .nodes
        .into_iter()
        .find(|(id, _)| *id == target)
        .unwrap();
    let bounds = grip.bounds().unwrap();
    assert_eq!(
        (bounds.x0, bounds.x1, grip.numeric_value()),
        (1., 2., Some(2222.))
    );
    assert!(grip.supports_action(Action::Decrement));
}

#[cfg(feature = "accessibility")]
#[test]
fn reading_then_setting_the_split_accessibility_minimum_does_not_move_a_large_pane() {
    use accesskit::{Action, ActionData, ActionRequest, NodeId as AxId, TreeId};
    let (mut panel, grip) = inset_split_with_minimum(0, 1, 0, [5000, 0]);
    let mut arrangement = None;
    arrange_split(&mut panel, &mut arrangement, 10002, 1.);
    let scene = &mut panel.model.scene;
    let widgets = &mut panel.widgets.as_mut().unwrap().widgets;
    let viewport = scene.widget_viewport();
    let target = AxId(grip.a11y_number());
    let (_, node) = widgets
        .ax_project(scene, "Split", viewport, 1.)
        .nodes
        .into_iter()
        .find(|(id, _)| *id == target)
        .unwrap();
    let minimum = node.min_numeric_value().unwrap();
    assert_eq!(node.numeric_value(), Some(minimum));
    assert_eq!(node.bounds().unwrap().x0, 5000.);
    let request = ActionRequest {
        action: Action::SetValue,
        target_node: target,
        target_tree: TreeId::ROOT,
        data: Some(ActionData::NumericValue(minimum)),
    };
    assert_eq!(widgets.ax_action(scene, request, 1.), None);
    arrange_split(&mut panel, &mut arrangement, 10002, 1.);
    assert_eq!(panel.model.scene.widget_bounds(grip).unwrap().left, 5000);
}

#[cfg(feature = "accessibility")]
#[test]
fn pointer_and_accessibility_replace_a_queued_invisible_grip_at_the_same_edge() {
    use accesskit::{Action, ActionData, ActionRequest, NodeId as AxId, TreeId};
    for pointer in [true, false] {
        let (mut panel, grip) = inset_split(0, 1, 0);
        let mut arrangement = None;
        arrange_split(&mut panel, &mut arrangement, 5, 0.5);
        panel
            .apply_input(Input::WindowFocused { focused: true })
            .unwrap();
        panel.model.scene.set_focus(Some(grip)).unwrap();
        panel
            .widgets
            .as_mut()
            .unwrap()
            .widgets
            .set_split_share(&mut panel.model.scene, grip, 1111)
            .unwrap();
        if pointer {
            let move_to = |x| Input::PointerMoved {
                position: PointPx { x, y: 3 },
            };
            panel.apply_input(move_to(0)).unwrap();
            panel
                .apply_input(Input::PointerButton {
                    button: PointerButton::Primary,
                    phase: Phase::Pressed,
                })
                .unwrap();
            panel.apply_input(move_to(1)).unwrap();
        } else {
            let request = ActionRequest {
                action: Action::SetValue,
                target_node: AxId(grip.a11y_number()),
                target_tree: TreeId::ROOT,
                data: Some(ActionData::NumericValue(2222.)),
            };
            assert!(
                panel
                    .widgets
                    .as_mut()
                    .unwrap()
                    .widgets
                    .ax_action(&mut panel.model.scene, request, 0.5)
                    .is_some()
            );
        }
        arrange_split(&mut panel, &mut arrangement, 5, 0.5);
        let bounds = panel.model.scene.widget_bounds(grip).unwrap();
        assert_eq!((bounds.left, bounds.right), (1, 2));
    }
}

#[cfg(feature = "accessibility")]
#[test]
fn single_reachable_grip_advertises_absolute_recovery_without_relative_actions() {
    use accesskit::{Action, ActionData, ActionRequest, NodeId as AxId, TreeId};
    let (mut panel, grip) = inset_split_with_minimum(0, 1, 10_000, [1, 1]);
    let mut arrangement = None;
    arrange_split(&mut panel, &mut arrangement, 2, 0.5);
    let scene = &mut panel.model.scene;
    let widgets = &mut panel.widgets.as_mut().unwrap().widgets;
    let target = AxId(grip.a11y_number());
    widgets.set_split_share(scene, grip, 0).unwrap();
    let viewport = scene.widget_viewport();
    let (_, node) = widgets
        .ax_project(scene, "Split", viewport, 0.5)
        .nodes
        .into_iter()
        .find(|(id, _)| *id == target)
        .unwrap();
    let value = node.numeric_value().unwrap();
    assert_eq!(
        (value, node.min_numeric_value(), node.max_numeric_value()),
        (6667., Some(value), Some(value))
    );
    assert!(!node.supports_action(Action::Increment));
    assert!(!node.supports_action(Action::Decrement));
    assert!(node.supports_action(Action::SetValue));
    let request = ActionRequest {
        action: Action::SetValue,
        target_node: target,
        target_tree: TreeId::ROOT,
        data: Some(ActionData::NumericValue(value)),
    };
    assert!(widgets.ax_action(scene, request, 0.5).is_some());
    arrange_split(&mut panel, &mut arrangement, 2, 0.5);
    let bounds = panel.model.scene.widget_bounds(grip).unwrap();
    assert_eq!((bounds.left, bounds.right), (1, 2));
}
