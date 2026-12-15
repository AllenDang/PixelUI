use super::*;

#[test]
fn split_ratio_requests_layout_even_without_old_pixels() {
    let (mut panel, grip) = inset_split(0, 1, 1111);
    let mut arrangement = None;
    arrange_split(&mut panel, &mut arrangement, 5, 0.5);
    let scene = &mut panel.model.scene;
    assert!(
        scene.widget_clip(grip).is_none(),
        "precondition: invisible grip"
    );
    let _ = scene.take_damage();
    assert!(
        panel
            .widgets
            .as_mut()
            .unwrap()
            .widgets
            .set_split_share(scene, grip, 0)
            .unwrap()
            .is_some()
    );
    assert!(panel.model.layout.as_ref().unwrap().needs_arrangement());
    assert!(!scene.has_damage(), "no old divider pixels are visible");
    assert!(
        panel.frame_pending(),
        "normal runner must see a wake signal"
    );
    arrange_split(&mut panel, &mut arrangement, 5, 0.5);
    assert!(
        panel.model.scene.widget_clip(grip).is_some(),
        "forced layout can recover grip"
    );
}

#[test]
fn resize_centers_dialog_before_arranging_its_scroll_content() {
    use crate::widgets::{OverlayKind, OverlayPlacement};
    let viewport = extent(100).bounds().unwrap();
    let mut scene = Scene::new(viewport).unwrap();
    let mut insert = |parent, visible, input| {
        scene
            .insert(NodeSpec {
                parent,
                bounds: viewport,
                visible,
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
    let root = insert(None, false, false);
    let scroll = insert(Some(root), true, true);
    let clip = insert(Some(scroll), true, false);
    let leaf = insert(Some(clip), true, true);
    let layout = |node| {
        MeasuredLayout::measure(&LayoutNode::Leaf {
            node,
            preferred: LogicalSize {
                width: 40,
                height: 25,
            },
        })
        .unwrap()
    };
    let theme = Theme::default();
    let mut widgets = Widgets::new(theme).unwrap();
    widgets
        .bind(&scene, root, Widget::Overlay(OverlayKind::Dialog))
        .unwrap();
    widgets
        .bind_managed(
            &scene,
            scroll,
            Widget::ScrollArea(Box::new(ScrollArea::new(clip, layout(leaf)))),
        )
        .unwrap();
    widgets
        .layout_overlay(&scene, root, OverlayPlacement::Center, layout(scroll))
        .unwrap();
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
        .widgets
        .as_mut()
        .unwrap()
        .widgets
        .open_overlay(&mut panel.model.scene, root)
        .unwrap();
    let mut arrangement = None;
    resize(&mut panel, &mut arrangement, 100).unwrap();
    let before = panel.model.scene.widget_clip(leaf).unwrap();
    panel.model.scene.set_focus(Some(leaf)).unwrap();
    panel.model.scene.set_capture(Some(leaf)).unwrap();
    resize(&mut panel, &mut arrangement, 300).unwrap();
    assert_eq!(
        (
            panel.model.scene.widget_clip(leaf).map(|r| r.left),
            panel.model.scene.focus(),
            panel.model.scene.capture_owner()
        ),
        (Some(before.left + 100), Some(leaf), Some(leaf))
    );
}

#[test]
fn runtime_scroll_binding_cannot_claim_an_outer_leaf() {
    let (mut window, [spacer, _, _]) = scroll_flow_window();
    let scene = &mut window.view.scene;
    let spec = scene.widget_spec(spacer).unwrap();
    let pane = scene.insert(spec).unwrap();
    let clip = scene
        .insert(NodeSpec {
            parent: Some(pane),
            ..spec
        })
        .unwrap();
    let child = scene
        .insert(NodeSpec {
            parent: Some(clip),
            ..spec
        })
        .unwrap();
    let leaf = LayoutNode::Leaf {
        node: child,
        preferred: LogicalSize {
            width: 15,
            height: 15,
        },
    };
    window.view.layout = Some(MeasuredLayout::measure(&leaf).unwrap());
    let mut panel = widget_panel(window).unwrap();
    let mut arrangement = None;
    resize(&mut panel, &mut arrangement, 45).unwrap();
    let old = panel.model.scene.widget_bounds(child);
    let state = panel.widgets.as_mut().unwrap();
    state
        .widgets
        .bind(
            &panel.model.scene,
            pane,
            Widget::ScrollArea(Box::new(ScrollArea::new(
                clip,
                MeasuredLayout::measure(&leaf).unwrap(),
            ))),
        )
        .unwrap();
    assert!(panel.frame_pending());
    let scene = &mut panel.model.scene;
    scene
        .set_bounds(
            pane,
            RectPx {
                left: 20,
                top: 10,
                right: 42,
                bottom: 32,
            },
        )
        .unwrap();
    scene.take_damage();
    assert!(
        matches!(panel.widgets.as_mut().unwrap().widgets.set_scroll_area_offset(
        scene, pane, crate::widgets::ScrollOffsetPx { x: 0, y: 0 },
    ), Err(WidgetError::DuplicateNode { node }) if node == child)
    );
    assert_eq!(scene.widget_bounds(child), old);
    assert!(!scene.has_damage());
    assert!(
        matches!(resize(&mut panel, &mut arrangement, 100), Err(SceneAppError::Widget(WidgetError::DuplicateNode { node })) if node == child)
    );
    assert_eq!(panel.model.scene.widget_bounds(child), old);
}

#[test]
fn runtime_overlay_cannot_place_an_outer_leaf_before_admission() {
    use crate::widgets::{OverlayKind, OverlayPlacement};
    let (mut window, [spacer, _, _]) = scroll_flow_window();
    let scene = &mut window.view.scene;
    let template = scene.widget_spec(spacer).unwrap();
    let root = scene
        .insert(NodeSpec {
            visible: false,
            ..template
        })
        .unwrap();
    let child = scene
        .insert(NodeSpec {
            parent: Some(root),
            ..template
        })
        .unwrap();
    let leaf = LayoutNode::Leaf {
        node: child,
        preferred: LogicalSize {
            width: 15,
            height: 15,
        },
    };
    window
        .widgets
        .bind(scene, root, Widget::Overlay(OverlayKind::Dialog))
        .unwrap();
    window.view.layout = Some(MeasuredLayout::measure(&leaf).unwrap());
    let mut panel = widget_panel(window).unwrap();
    resize(&mut panel, &mut None, 100).unwrap();
    let scene = &mut panel.model.scene;
    let before = (
        scene.widget_spec(root),
        scene.widget_bounds(child),
        scene.focus(),
    );
    scene.take_damage();
    let widgets = &mut panel.widgets.as_mut().unwrap().widgets;
    widgets
        .layout_overlay(
            scene,
            root,
            OverlayPlacement::Center,
            MeasuredLayout::measure(&leaf).unwrap(),
        )
        .unwrap();
    assert!(
        matches!(widgets.open_overlay(scene, root), Err(WidgetError::DuplicateNode { node }) if node == child)
    );
    assert_eq!(
        (
            scene.widget_spec(root),
            scene.widget_bounds(child),
            scene.focus()
        ),
        before
    );
    assert_eq!(scene.modal_root(), None);
    assert!(!scene.has_damage());
}

#[cfg(any(
    all(target_os = "macos", feature = "macos-native-shell-experiment"),
    all(
        target_os = "linux",
        target_env = "gnu",
        feature = "linux-native-shell-experiment"
    )
))]
#[test]
fn failed_native_arrangement_blocks_input_and_submit_until_a_good_resize() {
    let (mut window, [_, _, child]) = scroll_flow_window();
    let scene = &mut window.view.scene;
    let clip = scene.widget_spec(child).unwrap().parent.unwrap();
    let outer = scene.widget_spec(clip).unwrap().parent.unwrap();
    // Replace the fixture registry: the content fits in i32 at 1×, not at 2×.
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let layout = MeasuredLayout::measure(&LayoutNode::Leaf {
        node: child,
        preferred: LogicalSize {
            width: 1_100_000_000,
            height: 20,
        },
    })
    .unwrap();
    widgets
        .bind(
            scene,
            outer,
            Widget::ScrollArea(Box::new(ScrollArea::new(clip, layout))),
        )
        .unwrap();
    window.widgets = widgets;
    let mut frame = NativeWidgetFrame::new(window).unwrap();
    let tab = Input::Key {
        key: Key::Tab(FocusDirection::Forward),
        phase: Phase::Pressed,
    };
    frame.resize(extent(100), 1.).unwrap();
    let mut recover = |before: bool, changes: &[bool], expected: bool| {
        frame
            .input(Input::WindowFocused { focused: before }, false)
            .unwrap();
        assert!(frame.resize(extent(110), 2.).is_err());
        for &focused in changes {
            frame
                .input(Input::WindowFocused { focused }, false)
                .unwrap();
        }
        frame.input(tab, false).unwrap();
        frame
            .submit(None, |_, _, _| {
                panic!("failed arrangement must not submit with the old extent")
            })
            .unwrap();
        frame.resize(extent(100), 1.).unwrap();
        let mut submitted = None;
        frame
            .submit(None, |extent, _, _| {
                submitted = Some(extent);
                Ok(())
            })
            .unwrap();
        assert_eq!(submitted, Some(extent(100)));
        frame.input(tab, false).unwrap();
        #[cfg(feature = "accessibility")]
        assert_eq!(
            frame.accessibility_tree().unwrap().focus != accesskit::NodeId(0),
            expected
        );
        #[cfg(not(feature = "accessibility"))]
        let _ = expected;
    };
    recover(false, &[true], true);
    recover(true, &[], true);
    recover(true, &[false], false);
}
