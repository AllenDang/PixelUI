use super::*;
use crate::{
    controls::{ButtonStyle, ControlId, ControlKind, ControlSpec},
    input::InputState,
    layout::LayoutNode,
    scene::FocusDirection,
    widgets::{OverlayKind, OverlayPlacement},
};

const fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RectPx {
    RectPx {
        left,
        top,
        right,
        bottom,
    }
}

const VIEW: RectPx = rect(0, 0, 240, 180);
const SIZE: LogicalSize = LogicalSize {
    width: 90,
    height: 78,
};
const MINIMUM: LogicalSize = LogicalSize {
    width: 64,
    height: 52,
};

struct Harness {
    scene: Scene,
    widgets: Widgets,
    input: InputState,
    scale: f64,
}

impl Harness {
    fn new() -> Self {
        let mut h = Self {
            scene: Scene::new(VIEW).unwrap(),
            widgets: Widgets::new(Theme::default()).unwrap(),
            input: InputState::default(),
            scale: 1.,
        };
        h.send(Input::WindowFocused { focused: true });
        h
    }

    fn panel(
        &mut self,
        parent: Option<NodeId>,
        position: [u32; 2],
        resizable: bool,
    ) -> FloatingPanel {
        FloatingPanel::install(
            &mut self.scene,
            &mut self.widgets,
            parent,
            FloatingPanelSpec {
                title: "Inspector".into(),
                position,
                size: SIZE,
                resize_minimum: resizable.then_some(MINIMUM),
            },
        )
        .unwrap()
    }

    fn node(&mut self, parent: Option<NodeId>, bounds: RectPx, interactive: bool) -> NodeId {
        self.scene
            .insert(NodeSpec {
                parent,
                bounds,
                visible: true,
                hit_testable: interactive,
                focusable: interactive,
                fill: Rgba {
                    red: 0,
                    green: 0,
                    blue: 0,
                    alpha: 0,
                },
            })
            .unwrap()
    }

    fn overlay(&mut self, kind: OverlayKind, bounds: RectPx) -> NodeId {
        let root = self.node(None, bounds, false);
        self.scene.set_visible(root, false).unwrap();
        self.widgets
            .bind(&self.scene, root, Widget::Overlay(kind))
            .unwrap();
        root
    }

    fn leaf(node: NodeId) -> MeasuredLayout {
        MeasuredLayout::measure(&LayoutNode::Leaf {
            node,
            preferred: SIZE,
        })
        .unwrap()
    }

    fn button(&mut self, node: NodeId, id: u32) {
        self.widgets
            .bind_managed(
                &self.scene,
                node,
                Widget::Control {
                    id: ControlId(id),
                    label: "Apply".into(),
                    skin: None,
                    spec: ControlSpec {
                        enabled: true,
                        kind: ControlKind::Button(ButtonStyle::Primary),
                    },
                },
            )
            .unwrap();
    }

    fn send(&mut self, event: Input) -> Option<WidgetMessage> {
        let route = self.input.apply_with_hits(
            &mut self.scene,
            event,
            |scene, node| self.widgets.accepts_input_owner(scene, node),
            |fill, point| self.widgets.custom_hit(fill, point, self.scale),
        );
        self.widgets
            .dispatch(
                &mut self.scene,
                event,
                route,
                self.input.pointer(),
                self.scale,
            )
            .unwrap()
    }

    fn pointer(&mut self, x: i32, y: i32) -> Option<WidgetMessage> {
        self.send(Input::PointerMoved {
            position: PointPx { x, y },
        })
    }

    fn primary(&mut self, phase: Phase) -> Option<WidgetMessage> {
        self.send(Input::PointerButton {
            button: PointerButton::Primary,
            phase,
        })
    }

    fn key(&mut self, key: Key) -> Option<WidgetMessage> {
        self.send(Input::Key {
            key,
            phase: Phase::Pressed,
        })
    }

    fn reflow(&mut self, viewport: RectPx, scale: f64) {
        self.scale = scale;
        self.scene.set_viewport(viewport).unwrap();
        self.widgets
            .reflow_overlays(&mut self.scene, scale)
            .unwrap();
    }
}

#[test]
fn title_capture_moves_body_and_leaves_the_window_nonmodal() {
    let mut h = Harness::new();
    let background = h.node(None, VIEW, true);
    h.button(background, 1);
    h.scene.set_focus(Some(background)).unwrap();
    let panel = h.panel(None, [20, 25], true);
    assert_eq!(h.scene.focus(), Some(background));
    assert_eq!(h.scene.modal_root(), None);
    let body = h.node(Some(panel.body()), rect(0, 0, 0, 0), true);
    h.button(body, 2);
    panel
        .layout_body(&mut h.scene, &mut h.widgets, Harness::leaf(body))
        .unwrap();
    let before = h.scene.widget_bounds(body).unwrap();
    h.pointer(31, 32);
    h.primary(Phase::Pressed);
    assert_eq!(h.scene.capture_owner(), Some(panel.title));
    h.scene.take_damage();
    let event = h.pointer(101, 74).unwrap();
    assert!(panel.is_geometry_change(&event));
    assert_eq!(panel.bounds(&h.scene), Some(rect(90, 67, 180, 145)));
    let after = h.scene.widget_bounds(body).unwrap();
    assert_eq!(
        after,
        rect(
            before.left + 70,
            before.top + 42,
            before.right + 70,
            before.bottom + 42
        )
    );
    assert_eq!(h.scene.take_damage(), Some(rect(20, 25, 180, 145)));
    h.primary(Phase::Released);
    h.pointer(after.left + 2, after.top + 2);
    h.primary(Phase::Pressed);
    assert!(
        matches!(h.primary(Phase::Released), Some(WidgetMessage::Control(e)) if e.node == body)
    );
    h.pointer(3, 3);
    h.primary(Phase::Pressed);
    assert!(
        matches!(h.primary(Phase::Released), Some(WidgetMessage::Control(e)) if e.node == background)
    );
    assert_eq!(h.scene.focus(), Some(background));
}

#[test]
fn grip_resizes_from_its_fixed_leading_corner_and_respects_limits() {
    let mut h = Harness::new();
    let panel = h.panel(None, [30, 30], true);
    h.pointer(117, 105);
    h.primary(Phase::Pressed);
    assert_eq!(h.scene.capture_owner(), panel.grip);
    assert!(panel.is_geometry_change(&h.pointer(-50, -50).unwrap()));
    assert_eq!(panel.bounds(&h.scene), Some(rect(30, 30, 94, 82)));
    assert!(h.pointer(-70, -70).is_none());
    assert!(panel.is_geometry_change(&h.pointer(500, 500).unwrap()));
    assert_eq!(panel.bounds(&h.scene), Some(rect(30, 30, 240, 180)));
    h.primary(Phase::Released);
    let event = h.key(Key::Left).unwrap();
    assert!(panel.is_geometry_change(&event));
    assert_eq!(panel.bounds(&h.scene), Some(rect(30, 30, 232, 180)));
}

#[test]
fn tab_reaches_title_and_disabled_resize_adds_no_grip_or_focus_stop() {
    let mut h = Harness::new();
    let panel = h.panel(None, [30, 30], false);
    assert!(panel.grip.is_none());
    h.key(Key::Tab(FocusDirection::Forward));
    assert_eq!(h.scene.focus(), Some(panel.title));
    let event = h.key(Key::Down).unwrap();
    assert!(panel.is_geometry_change(&event));
    assert_eq!(panel.bounds(&h.scene), Some(rect(30, 38, 120, 116)));
    assert_eq!(
        h.scene.hit_test(PointPx { x: 119, y: 115 }),
        Some(panel.root())
    );
    h.key(Key::Tab(FocusDirection::Forward));
    assert_eq!(h.scene.focus(), Some(panel.title));
}

#[test]
fn opening_dialog_lays_out_only_floating_title_before_selecting_modal_focus() {
    let mut h = Harness::new();
    let opener = h.node(None, VIEW, true);
    h.button(opener, 1);
    h.scene.set_focus(Some(opener)).unwrap();
    let dialog = h.overlay(OverlayKind::Dialog, VIEW);
    let panel = h.panel(Some(dialog), [20, 25], false);
    assert!(h.scene.widget_clip(panel.title).is_none());

    h.widgets.open_overlay(&mut h.scene, dialog).unwrap();
    assert_eq!(h.scene.modal_root(), Some(dialog));
    assert_eq!(h.scene.focus(), Some(panel.title));
    assert_eq!(panel.bounds(&h.scene), Some(rect(20, 25, 110, 103)));
    assert_eq!(h.scene.hit_test(PointPx { x: 3, y: 3 }), None);

    h.reflow(VIEW, 1.);
    assert!(panel.is_geometry_change(&h.key(Key::Right).unwrap()));
    assert_eq!(panel.bounds(&h.scene), Some(rect(28, 25, 118, 103)));
    h.key(Key::Tab(FocusDirection::Forward));
    assert_eq!(h.scene.focus(), Some(panel.title));

    h.widgets.close_overlay(&mut h.scene, dialog).unwrap();
    assert_eq!(h.scene.modal_root(), None);
    assert_eq!(h.scene.focus(), Some(opener));
    assert!(h.scene.widget_clip(panel.title).is_none());
}

#[test]
fn unplaceable_popup_does_not_show_panel_or_take_input_ownership() {
    let mut h = Harness::new();
    let opener = h.node(None, VIEW, true);
    h.button(opener, 1);
    h.scene.set_focus(Some(opener)).unwrap();
    h.scene.set_capture(Some(opener)).unwrap();
    let anchor = h.node(None, VIEW, false);
    h.scene.set_visible(anchor, false).unwrap();
    let popup = h.overlay(OverlayKind::Popup, VIEW);
    let panel = h.panel(Some(popup), [0, 0], false);
    let leaf = h.node(Some(popup), rect(0, 0, 0, 0), false);
    h.widgets
        .layout_overlay(
            &h.scene,
            popup,
            OverlayPlacement::Anchor(anchor),
            Harness::leaf(leaf),
        )
        .unwrap();

    h.widgets.open_overlay(&mut h.scene, popup).unwrap();
    assert!(!h.scene.widget_spec(popup).unwrap().visible);
    assert!(h.scene.widget_clip(panel.title).is_none());
    assert_eq!(h.scene.modal_root(), None);
    assert_eq!(h.scene.focus(), Some(opener));
    assert_eq!(h.scene.capture_owner(), Some(opener));
}

#[test]
fn dialog_with_failed_panel_layout_rolls_back_visibility_and_input_scope() {
    let mut h = Harness::new();
    let opener = h.node(None, VIEW, true);
    h.button(opener, 1);
    h.scene.set_focus(Some(opener)).unwrap();
    h.scene.set_capture(Some(opener)).unwrap();
    // The visible panel's width cannot be represented in body-local physical coordinates.
    let wide = rect(i32::MIN, 0, i32::MAX, VIEW.bottom);
    let dialog = h.overlay(OverlayKind::Dialog, wide);
    let panel = FloatingPanel::install(
        &mut h.scene,
        &mut h.widgets,
        Some(dialog),
        FloatingPanelSpec {
            title: "Inspector".into(),
            position: [0, 0],
            size: LogicalSize {
                width: u32::MAX,
                ..SIZE
            },
            resize_minimum: None,
        },
    )
    .unwrap();
    let leaf = h.node(Some(panel.body()), rect(0, 0, 0, 0), true);
    panel
        .layout_body(&mut h.scene, &mut h.widgets, Harness::leaf(leaf))
        .unwrap();
    h.scene.set_viewport(wide).unwrap();

    assert!(matches!(
        h.widgets.open_overlay(&mut h.scene, dialog),
        Err(WidgetError::IncompatibleProperty { node }) if node == panel.body()
    ));
    assert!(!h.scene.widget_spec(dialog).unwrap().visible);
    assert!(h.scene.widget_clip(panel.title).is_none());
    assert_eq!(h.scene.modal_root(), None);
    assert_eq!(h.scene.focus(), Some(opener));
    assert_eq!(h.scene.capture_owner(), Some(opener));

    h.scene.set_viewport(VIEW).unwrap();
    h.widgets.open_overlay(&mut h.scene, dialog).unwrap();
    assert_eq!(h.scene.modal_root(), Some(dialog));
    assert_eq!(h.scene.focus(), Some(panel.title));
    assert_eq!(h.scene.capture_owner(), None);
}

#[test]
fn window_blur_cancels_drag_and_later_panel_has_pointer_priority() {
    let mut h = Harness::new();
    let lower = h.panel(None, [20, 20], false);
    let upper = h.panel(None, [30, 22], false);
    h.pointer(40, 27);
    h.primary(Phase::Pressed);
    assert_eq!(h.scene.capture_owner(), Some(upper.title));
    h.send(Input::WindowFocused { focused: false });
    assert_eq!(h.scene.capture_owner(), None);
    h.send(Input::WindowFocused { focused: true });
    assert!(h.pointer(51, 28).is_none());
    assert_eq!(upper.bounds(&h.scene), Some(rect(30, 22, 120, 100)));
    assert_eq!(lower.bounds(&h.scene), Some(rect(20, 20, 110, 98)));
    h.scene.set_visible(upper.root(), false).unwrap();
    h.primary(Phase::Pressed);
    assert_eq!(h.scene.capture_owner(), Some(lower.title));
    h.scene.remove(lower.root()).unwrap();
    assert_eq!(h.scene.capture_owner(), None);
    assert!(h.primary(Phase::Released).is_none());
    h.reflow(VIEW, 1.);
}

#[test]
fn parent_clip_and_dpi_reflow_do_not_overwrite_requested_geometry() {
    let mut h = Harness::new();
    let host = h.node(None, rect(20, 10, 225, 170), false);
    let panel = h.panel(Some(host), [100, 50], true);
    assert_eq!(panel.bounds(&h.scene), Some(rect(120, 60, 210, 138)));
    h.reflow(rect(0, 0, 65, 45), 1.);
    assert_eq!(panel.bounds(&h.scene), Some(rect(20, 10, 65, 45)));
    h.reflow(VIEW, 1.);
    assert_eq!(panel.bounds(&h.scene), Some(rect(120, 60, 210, 138)));
    h.reflow(VIEW, 1.25);
    assert_eq!(panel.bounds(&h.scene), Some(rect(112, 72, 225, 170)));
    h.pointer(116, 75);
    h.primary(Phase::Pressed);
    assert!(panel.is_geometry_change(&h.pointer(115, 74).unwrap()));
    assert_eq!(panel.bounds(&h.scene), Some(rect(111, 71, 224, 169)));
}

#[test]
fn fractional_dpi_fills_panel_body_and_clips_rounding_overflow() {
    for (scale, logical_width, host_width, body_width, leaf_width) in [
        (1.25, 89, 150, 111, 111), // requested width rounds down to 111 px
        (1.25, 90, 112, 112, 113), // clipped width rounds back up to 113 px
        (1.75, 90, 118, 118, 119), // nearest width snaps to only 117 px
    ] {
        let mut h = Harness::new();
        let host = h.node(None, rect(20, 10, 20 + host_width, 170), false);
        let panel = FloatingPanel::install(
            &mut h.scene,
            &mut h.widgets,
            Some(host),
            FloatingPanelSpec {
                title: "Inspector".into(),
                position: [0, 0],
                size: LogicalSize {
                    width: logical_width,
                    ..SIZE
                },
                resize_minimum: None,
            },
        )
        .unwrap();
        let leaf = h.node(Some(panel.body()), rect(0, 0, 0, 0), true);
        h.button(leaf, 1);
        panel
            .layout_body(&mut h.scene, &mut h.widgets, Harness::leaf(leaf))
            .unwrap();
        h.reflow(VIEW, scale);

        let body = h.scene.widget_bounds(panel.body()).unwrap();
        assert_eq!(body.right - body.left, body_width);
        h.pointer(body.right - 1, body.top + 1);
        h.primary(Phase::Pressed);
        assert!(
            matches!(h.primary(Phase::Released), Some(WidgetMessage::Control(e)) if e.node == leaf),
            "last body column did not hit the leaf at {scale}×"
        );
        let bounds = h.scene.widget_bounds(leaf).unwrap();
        assert_eq!(bounds.right - bounds.left, leaf_width);
        assert_eq!(h.scene.widget_clip(leaf), Some(body));
        assert_eq!(
            h.scene.hit_test(PointPx {
                x: body.right,
                y: body.top + 1
            }),
            None
        );
    }
}

#[test]
fn scroll_hosts_and_panel_body_scroll_reflow_in_ancestor_order() {
    use crate::widgets::{ScrollArea, ScrollOffsetPx};

    let mut h = Harness::new();
    let empty = rect(0, 0, 0, 0);
    let outer = h.node(None, rect(10, 10, 230, 170), true);
    let outer_clip = h.node(Some(outer), empty, false);
    let header = h.node(Some(outer_clip), empty, false);
    let host = h.node(Some(outer_clip), empty, false);
    let leaves = [
        LayoutNode::Leaf {
            node: header,
            preferred: LogicalSize {
                width: 190,
                height: 32,
            },
        },
        LayoutNode::Leaf {
            node: host,
            preferred: LogicalSize {
                width: 190,
                height: 180,
            },
        },
    ];
    let outer_layout = MeasuredLayout::measure(&LayoutNode::Column {
        children: &leaves,
        gap: 0,
    })
    .unwrap();
    h.widgets
        .bind_managed(
            &h.scene,
            outer,
            Widget::ScrollArea(Box::new(ScrollArea::new(outer_clip, outer_layout))),
        )
        .unwrap();

    let panel = h.panel(Some(host), [10, 7], true);
    let inner = h.node(Some(panel.body()), empty, true);
    let inner_clip = h.node(Some(inner), empty, false);
    let content = h.node(Some(inner_clip), empty, true);
    h.button(content, 1);
    let inner_layout = MeasuredLayout::measure(&LayoutNode::Leaf {
        node: content,
        preferred: LogicalSize {
            width: 60,
            height: 120,
        },
    })
    .unwrap();
    h.widgets
        .bind_managed(
            &h.scene,
            inner,
            Widget::ScrollArea(Box::new(ScrollArea::new(inner_clip, inner_layout))),
        )
        .unwrap();
    panel
        .layout_body(&mut h.scene, &mut h.widgets, Harness::leaf(inner))
        .unwrap();

    assert!(h.scene.widget_clip(panel.root()).is_none());
    h.reflow(VIEW, 1.);
    let opening = panel.bounds(&h.scene).unwrap();
    assert_eq!(opening, rect(20, 49, 110, 127));
    let initial_content = h.scene.widget_bounds(content).unwrap();
    assert!(h.scene.widget_clip(content).is_some());
    assert_eq!(
        h.widgets.scroll_area_offset(&h.scene, inner),
        Some(ScrollOffsetPx { x: 0, y: 0 })
    );

    h.pointer(15, 15);
    h.send(Input::Scroll {
        delta_x_px: 0,
        delta_y_px: 12,
    });
    h.reflow(VIEW, 1.);
    let scrolled = panel.bounds(&h.scene).unwrap();
    assert_eq!(scrolled.top, opening.top - 12);
    assert_eq!(
        h.scene.widget_bounds(content).unwrap().top,
        initial_content.top - 12
    );

    h.pointer(scrolled.left + 6, scrolled.top + 6);
    h.primary(Phase::Pressed);
    let changed = h.pointer(scrolled.left + 17, scrolled.top + 15).unwrap();
    assert!(panel.is_geometry_change(&changed));
    h.primary(Phase::Released);
    h.reflow(VIEW, 1.);
    let moved = panel.bounds(&h.scene).unwrap();
    assert_eq!(
        moved,
        rect(
            scrolled.left + 11,
            scrolled.top + 9,
            scrolled.right + 11,
            scrolled.bottom + 9
        )
    );
    let clip = h.scene.widget_clip(inner_clip).unwrap();
    let before_wheel = h.scene.widget_bounds(content).unwrap();
    assert_eq!(before_wheel.left, initial_content.left + 11);
    assert_eq!(before_wheel.top, initial_content.top - 12 + 9);

    h.pointer(clip.left + 2, clip.top + 2);
    h.send(Input::Scroll {
        delta_x_px: 0,
        delta_y_px: 15,
    });
    h.reflow(VIEW, 1.);
    assert_eq!(
        h.scene.widget_bounds(content).unwrap().top,
        before_wheel.top - 15
    );
    assert_eq!(h.scene.widget_clip(inner_clip), Some(clip));
    assert_eq!(panel.bounds(&h.scene), Some(moved));

    h.scene.set_bounds(outer, rect(10, 10, 90, 170)).unwrap();
    h.reflow(VIEW, 1.);
    let resized = panel.bounds(&h.scene).unwrap();
    let host_clip = h.scene.widget_clip(host).unwrap();
    assert_eq!(
        (resized.left, resized.right),
        (host_clip.left, host_clip.right)
    );
    assert_eq!(h.scene.widget_clip(inner_clip).unwrap().left, resized.left);
}

#[test]
fn measured_body_rejects_foreign_or_multiply_owned_geometry() {
    let mut h = Harness::new();
    let panel = h.panel(None, [20, 20], false);
    let outside = h.node(None, VIEW, false);
    assert!(
        matches!(panel.layout_body(&mut h.scene, &mut h.widgets, Harness::leaf(outside)),
        Err(WidgetError::IncompatibleProperty { node }) if node == outside)
    );
    let body = h.node(Some(panel.body()), rect(0, 0, 0, 0), false);
    let outer = Harness::leaf(body);
    h.widgets.attach_layout(Some(&outer));
    assert!(
        matches!(panel.layout_body(&mut h.scene, &mut h.widgets, Harness::leaf(body)),
        Err(WidgetError::DuplicateNode { node }) if node == body)
    );
    assert_eq!(h.scene.widget_bounds(body), Some(rect(0, 0, 0, 0)));
}

#[cfg(feature = "accessibility")]
#[test]
fn accessibility_bounds_follow_keyboard_movement_and_hide_with_panel() {
    let mut h = Harness::new();
    let panel = h.panel(None, [20, 20], true);
    let grip = panel.grip.unwrap();
    let id = accesskit::NodeId(grip.a11y_number());
    let project = |h: &mut Harness| {
        h.widgets
            .ax_project(&mut h.scene, "Test", VIEW, 1.)
            .nodes
            .into_iter()
            .find_map(|(node, item)| (node == id).then_some(item))
    };
    let before = project(&mut h).unwrap();
    assert_eq!(before.label(), Some("Resize panel: Inspector"));
    h.key(Key::Tab(FocusDirection::Forward));
    h.key(Key::Right);
    h.key(Key::Tab(FocusDirection::Forward));
    assert_eq!(h.scene.focus(), Some(grip));
    h.key(Key::Down);
    let after = project(&mut h).unwrap();
    let before = before.bounds().unwrap();
    let after = after.bounds().unwrap();
    assert_eq!(after.x0 - before.x0, 8.);
    assert_eq!(after.y0 - before.y0, 8.);
    h.scene.set_visible(panel.root(), false).unwrap();
    assert!(project(&mut h).is_none());
}
