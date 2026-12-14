use super::*;
use crate::{
    layout::{LayoutNode, LogicalSize},
    scene::{NodeId, NodeSpec},
    widgets::{ScrollArea, Theme, Widget},
};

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
