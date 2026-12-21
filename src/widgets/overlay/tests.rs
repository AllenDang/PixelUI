use super::*;
use crate::{
    controls::{ButtonStyle, ControlId, ControlKind, ControlSpec},
    input::{Input, InputState, Key, Phase, PointerButton, Shortcut},
    layout::LayoutNode,
    scene::{NodeSpec, PointPx, Rgba},
    widgets::{
        GroupKind, Theme, ToolbarItem, ToolbarSpec, WidgetMessage,
        components::floating::{FloatingPanel, FloatingPanelSpec},
    },
};
use std::time::{Duration, Instant};

struct Test {
    scene: Scene,
    widgets: Widgets,
    input: InputState,
}
const VIEW: RectPx = RectPx {
    left: 0,
    top: 0,
    right: 240,
    bottom: 180,
};
impl Test {
    fn new() -> Self {
        let mut t = Self {
            scene: Scene::new(VIEW).unwrap(),
            widgets: Widgets::new(Theme::default()).unwrap(),
            input: InputState::default(),
        };
        t.send(Input::WindowFocused { focused: true });
        t
    }
    fn add(&mut self, parent: Option<NodeId>, widget: Widget, visible: bool) -> NodeId {
        let input = matches!(widget, Widget::Control { .. } | Widget::CommandItem { .. });
        let node = self
            .scene
            .insert(NodeSpec {
                parent,
                bounds: VIEW,
                fill: Rgba {
                    red: 0,
                    green: 0,
                    blue: 0,
                    alpha: 0,
                },
                visible,
                focusable: input,
                hit_testable: input,
            })
            .unwrap();
        self.widgets.bind(&self.scene, node, widget).unwrap();
        node
    }
    fn place(&mut self, root: NodeId, placement: OverlayPlacement, rows: &[NodeId]) {
        let children: Vec<_> = rows
            .iter()
            .map(|&node| LayoutNode::Leaf {
                node,
                preferred: LogicalSize {
                    width: 82,
                    height: 25,
                },
            })
            .collect();
        let layout = MeasuredLayout::measure(&LayoutNode::Column {
            children: &children,
            gap: 0,
        })
        .unwrap();
        self.widgets
            .layout_overlay(&self.scene, root, placement, layout)
            .unwrap();
    }
    fn send(&mut self, event: Input) -> Option<WidgetMessage> {
        let route = self.input.apply(&mut self.scene, event);
        self.widgets
            .dispatch(&mut self.scene, event, route, self.input.pointer(), 1.)
            .unwrap()
    }
    fn key(&mut self, key: Key) -> Option<WidgetMessage> {
        self.send(Input::Key {
            key,
            phase: Phase::Pressed,
        })
    }
    fn enter(&mut self) -> Option<WidgetMessage> {
        self.key(Key::Enter);
        self.send(Input::Key {
            key: Key::Enter,
            phase: Phase::Released,
        })
    }
}
fn button(id: u32) -> Widget {
    control(id, ControlKind::Button(ButtonStyle::Primary))
}
fn control(id: u32, kind: ControlKind) -> Widget {
    Widget::Control {
        id: ControlId(id),
        spec: ControlSpec {
            kind,
            enabled: true,
        },
        label: "Command".into(),
        skin: None,
    }
}

#[test]
fn context_hierarchy_restores_focus_and_uses_the_shared_command() {
    let mut t = Test::new();
    let command = t.add(
        None,
        control(1, ControlKind::Check { checked: false }),
        true,
    );
    let menu = t.add(None, Widget::Overlay(OverlayKind::Menu), false);
    let branch = t.add(Some(menu), button(2), true);
    let submenu = t.add(None, Widget::Overlay(OverlayKind::Menu), false);
    let leaf = t.add(
        Some(submenu),
        Widget::CommandItem { id: ControlId(1) },
        true,
    );
    t.place(menu, OverlayPlacement::Context(command), &[branch]);
    t.place(submenu, OverlayPlacement::Side(branch), &[leaf]);
    t.widgets
        .bind_context_menu(&t.scene, command, menu)
        .unwrap();
    t.widgets
        .bind_menu_button(&t.scene, branch, submenu)
        .unwrap();
    let shortcut = Shortcut::new('g', false).unwrap();
    t.widgets.bind_shortcut(ControlId(1), shortcut).unwrap();
    t.scene.set_focus(Some(command)).unwrap();
    t.send(Input::PointerMoved {
        position: PointPx { x: 220, y: 166 },
    });
    for phase in [Phase::Pressed, Phase::Released] {
        t.send(Input::PointerButton {
            button: PointerButton::Secondary,
            phase,
        });
    }
    assert_eq!(t.scene.modal_root(), Some(menu));
    let parent_bounds = t.scene.widget_bounds(menu).unwrap();
    assert_eq!((parent_bounds.right, parent_bounds.bottom), (240, 166));
    assert_eq!(t.scene.focus(), Some(branch));
    assert!(t.key(Key::Command(shortcut)).is_none()); // Not represented in the active menu.
    t.key(Key::Right);
    assert_eq!(t.scene.modal_root(), Some(submenu));
    assert_eq!(t.scene.focus(), Some(leaf));
    assert_eq!(
        t.scene.widget_bounds(submenu).unwrap().right,
        parent_bounds.left
    );
    t.key(Key::Left);
    assert_eq!(t.scene.focus(), Some(branch));
    t.enter();
    let event = t.key(Key::Command(shortcut));
    assert!(
        matches!(event, Some(WidgetMessage::Control(event)) if event.node == leaf && event.control == ControlId(1) && event.change == crate::controls::ControlChange::Checked(true))
    );
    assert_eq!(t.scene.focus(), Some(command));
    assert_eq!(t.scene.widget_clip(menu), None);
    assert_eq!(t.scene.widget_clip(submenu), None);
    assert!(
        matches!(t.key(Key::Command(shortcut)), Some(WidgetMessage::Control(event)) if event.node == command && event.change == crate::controls::ControlChange::Checked(false))
    );
}

#[test]
fn dismissing_a_modal_does_not_restore_a_disabled_opener() {
    let mut t = Test::new();
    let opener = t.add(None, button(1), true);
    let dialog = t.add(None, Widget::Overlay(OverlayKind::Dialog), false);
    let inside = t.add(Some(dialog), button(2), true);
    t.place(dialog, OverlayPlacement::Center, &[inside]);
    t.scene.set_focus(Some(opener)).unwrap();
    t.widgets.open_overlay(&mut t.scene, dialog).unwrap();
    assert_eq!(t.scene.focus(), Some(inside));
    t.widgets
        .perform(
            &mut t.scene,
            ControlId(1),
            crate::controls::ControlAction::SetEnabled(false),
        )
        .unwrap();
    t.key(Key::Escape);
    assert_eq!(t.scene.focus(), None);
    #[cfg(feature = "accessibility")]
    assert_eq!(
        t.widgets
            .ax_project(&mut t.scene, "Dialog test", VIEW, 1.)
            .focus,
        accesskit::NodeId(0)
    );
}

#[test]
fn dismissing_a_modal_restores_an_opener_reenabled_before_dismissal() {
    let mut t = Test::new();
    let opener = t.add(None, button(1), true);
    let dialog = t.add(None, Widget::Overlay(OverlayKind::Dialog), false);
    let inside = t.add(Some(dialog), button(2), true);
    t.place(dialog, OverlayPlacement::Center, &[inside]);
    t.scene.set_focus(Some(opener)).unwrap();
    t.widgets.open_overlay(&mut t.scene, dialog).unwrap();
    for enabled in [false, true] {
        t.widgets
            .perform(
                &mut t.scene,
                ControlId(1),
                crate::controls::ControlAction::SetEnabled(enabled),
            )
            .unwrap();
        assert_eq!(t.scene.focus(), Some(inside));
    }
    t.key(Key::Escape);
    assert_eq!(t.scene.focus(), Some(opener));
}

#[test]
fn closing_a_dialog_cannot_restore_a_retired_alias_even_after_reenable() {
    for hide in [false, true] {
        let mut t = Test::new();
        let source = t.add(None, button(1), true);
        let alias = t.add(None, Widget::CommandItem { id: ControlId(1) }, true);
        let dialog = t.add(None, Widget::Overlay(OverlayKind::Dialog), false);
        let inside = t.add(Some(dialog), button(2), true);
        t.place(dialog, OverlayPlacement::Center, &[inside]);
        t.scene.set_focus(Some(alias)).unwrap();
        t.widgets.open_overlay(&mut t.scene, dialog).unwrap();
        for enabled in [false, true] {
            t.widgets
                .perform(
                    &mut t.scene,
                    ControlId(1),
                    crate::controls::ControlAction::SetEnabled(enabled),
                )
                .unwrap();
        }
        t.scene.remove(source).unwrap();
        assert_eq!(t.scene.focus(), Some(inside));
        if hide {
            t.scene.set_visible(dialog, false).unwrap();
        } else {
            t.key(Key::Escape);
        }
        assert_eq!(t.scene.focus(), None, "implicit exit: {hide}");
        #[cfg(feature = "accessibility")]
        assert_eq!(
            t.widgets.ax_project(&mut t.scene, "dialog", VIEW, 1.).focus,
            accesskit::NodeId(0)
        );
    }
}

#[test]
fn alert_cancel_is_default_and_escape_never_accepts() {
    let mut t = Test::new();
    let opener = t.add(None, button(1), true);
    let alert = t.add(None, Widget::Overlay(OverlayKind::Alert), false);
    let yes = t.add(Some(alert), button(2), true);
    let no = t.add(Some(alert), button(3), true);
    t.place(alert, OverlayPlacement::Center, &[yes, no]);
    t.widgets
        .bind_dialog_button(&t.scene, alert, yes, DialogOutcome::Accepted)
        .unwrap();
    t.widgets
        .bind_dialog_button(&t.scene, alert, no, DialogOutcome::Cancelled)
        .unwrap();
    t.scene.set_focus(Some(opener)).unwrap();
    t.widgets.open_overlay(&mut t.scene, alert).unwrap();
    assert_eq!(t.scene.focus(), Some(no));
    assert_eq!(
        t.enter(),
        Some(WidgetMessage::DialogResolved {
            node: alert,
            outcome: DialogOutcome::Cancelled
        })
    );
    assert_eq!(t.scene.focus(), Some(opener));
    t.widgets.open_overlay(&mut t.scene, alert).unwrap();
    assert_eq!(
        t.key(Key::Escape),
        Some(WidgetMessage::DialogResolved {
            node: alert,
            outcome: DialogOutcome::Dismissed
        })
    );
    t.widgets.open_overlay(&mut t.scene, alert).unwrap();
    #[cfg(feature = "accessibility")]
    {
        use accesskit::{Action, ActionRequest, NodeId as AxId, Role, TreeId};
        let update = t.widgets.ax_project(&mut t.scene, "Alert test", VIEW, 1.);
        assert!(
            update
                .nodes
                .iter()
                .any(|(id, node)| *id == AxId(alert.a11y_number())
                    && node.role() == Role::AlertDialog
                    && node.is_modal())
        );
        let event = t.widgets.ax_action(
            &mut t.scene,
            ActionRequest {
                action: Action::Click,
                target_node: AxId(yes.a11y_number()),
                target_tree: TreeId::ROOT,
                data: None,
            },
            1.,
        );
        assert_eq!(
            event,
            Some(WidgetMessage::DialogResolved {
                node: alert,
                outcome: DialogOutcome::Accepted
            })
        );
    }
}

#[test]
fn hover_help_is_delayed_once_and_f1_never_takes_focus_or_hit_test() {
    let mut t = Test::new();
    let anchor = t.add(None, button(1), true);
    t.scene
        .set_bounds(anchor, RectPx { bottom: 24, ..VIEW })
        .unwrap();
    let tip = t.add(
        None,
        Widget::Tooltip {
            text: "Help".into(),
        },
        false,
    );
    t.widgets
        .bind_tooltip(
            &t.scene,
            anchor,
            tip,
            LogicalSize {
                width: 80,
                height: 26,
            },
        )
        .unwrap();
    t.scene.set_focus(Some(anchor)).unwrap();
    let now = Instant::now();
    let pointer = PointPx { x: 3, y: 7 };
    t.widgets.tooltip_input(
        &mut t.scene,
        Input::PointerMoved { position: pointer },
        Some(anchor),
        now,
    );
    let due = now + Duration::from_millis(550);
    assert_eq!(
        t.widgets.tooltip_tick(&mut t.scene, 1., now, true),
        (Some(due), false)
    );
    assert_eq!(
        t.widgets.tooltip_tick(&mut t.scene, 1., due, true),
        (None, true)
    );
    assert_eq!(
        t.widgets.tooltip_tick(&mut t.scene, 1., due, true),
        (None, false)
    );
    assert_eq!(t.scene.hit_test(PointPx { x: 4, y: 27 }), None);
    t.send(Input::PointerLeft);
    assert_eq!(t.scene.widget_clip(tip), None);
    t.key(Key::Help);
    assert_eq!(
        t.widgets
            .tooltip_tick(&mut t.scene, 1.25, Instant::now(), true),
        (None, true)
    );
    assert_eq!(t.scene.focus(), Some(anchor));
    assert_eq!(
        t.widgets
            .tooltip_tick(&mut t.scene, 1.25, Instant::now(), false),
        (None, true)
    );
}

#[test]
fn toolbar_uses_a_contiguous_overflow_suffix_and_routes_more_to_alias() {
    let mut t = Test::new();
    let bar = t.add(
        None,
        Widget::Group {
            kind: GroupKind::Toolbar,
            label: "Commands".into(),
        },
        true,
    );
    t.scene
        .set_bounds(bar, RectPx { bottom: 28, ..VIEW })
        .unwrap();
    let a = t.add(Some(bar), button(1), true);
    let b = t.add(Some(bar), button(2), true);
    let more = t.add(Some(bar), button(3), true);
    let menu = t.add(None, Widget::Overlay(OverlayKind::Menu), false);
    let aa = t.add(Some(menu), Widget::CommandItem { id: ControlId(1) }, true);
    let bb = t.add(Some(menu), Widget::CommandItem { id: ControlId(2) }, true);
    t.place(menu, OverlayPlacement::Anchor(more), &[aa, bb]);
    t.widgets.bind_menu_button(&t.scene, more, menu).unwrap();
    t.widgets
        .bind_toolbar(
            &t.scene,
            ToolbarSpec {
                root: bar,
                more,
                items: vec![
                    ToolbarItem {
                        button: a,
                        overflow: aa,
                        width: 90,
                    },
                    ToolbarItem {
                        button: b,
                        overflow: bb,
                        width: 90,
                    },
                ],
                more_width: 45,
                menu_width: 90,
                row_height: 25,
            },
        )
        .unwrap();
    t.widgets.reflow_overlays(&mut t.scene, 1.).unwrap();
    assert_eq!(t.scene.widget_clip(more), None);
    t.scene.set_focus(Some(b)).unwrap();
    t.scene
        .set_bounds(
            bar,
            RectPx {
                right: 168,
                bottom: 28,
                ..VIEW
            },
        )
        .unwrap();
    t.widgets.reflow_overlays(&mut t.scene, 1.).unwrap();
    assert_eq!(t.scene.focus(), Some(more));
    assert_eq!(t.scene.widget_clip(b), None);
    assert_eq!(t.enter(), None);
    assert_eq!(t.scene.focus(), Some(bb));
    assert!(
        matches!(t.enter(), Some(WidgetMessage::Control(event)) if event.node == bb && event.control == ControlId(2))
    );
    assert_eq!(t.scene.focus(), Some(more));

    assert_eq!(t.enter(), None);
    assert_eq!(t.scene.focus(), Some(bb));
    assert_eq!(t.scene.modal_root(), Some(menu));
    t.scene
        .set_bounds(bar, RectPx { bottom: 28, ..VIEW })
        .unwrap();
    t.widgets.reflow_overlays(&mut t.scene, 1.).unwrap();
    assert_eq!(t.scene.modal_root(), None);
    assert!(t.scene.widget_clip(menu).is_none());
    assert_eq!(
        t.scene.focus(),
        Some(b),
        "return focus to the same command on the toolbar"
    );
    assert!(
        matches!(t.enter(), Some(WidgetMessage::Control(event)) if event.node == b && event.control == ControlId(2))
    );
}

fn three_commands() -> (Test, NodeId, NodeId, [NodeId; 3], Shortcut) {
    let (mut t, spec, nodes, chord) = prepare_three_commands(Test::new(), None);
    let (bar, more) = (spec.root, spec.more);
    t.widgets.bind_toolbar(&t.scene, spec).unwrap();
    (t, bar, more, nodes, chord)
}

fn prepare_three_commands(
    mut t: Test,
    parent: Option<NodeId>,
) -> (Test, ToolbarSpec, [NodeId; 3], Shortcut) {
    let bar = t.add(
        parent,
        Widget::Group {
            kind: GroupKind::Toolbar,
            label: "Commands".into(),
        },
        true,
    );
    let nodes = [1, 2, 3].map(|id| t.add(Some(bar), button(id), true));
    let more = t.add(Some(bar), button(4), true);
    let menu = t.add(None, Widget::Overlay(OverlayKind::Menu), false);
    let aliases =
        [1, 2, 3].map(|id| t.add(Some(menu), Widget::CommandItem { id: ControlId(id) }, true));
    t.place(menu, OverlayPlacement::Anchor(more), &aliases);
    t.widgets.bind_menu_button(&t.scene, more, menu).unwrap();
    let spec = ToolbarSpec {
        root: bar,
        more,
        items: nodes
            .into_iter()
            .zip(aliases)
            .map(|(button, overflow)| ToolbarItem {
                button,
                overflow,
                width: 70,
            })
            .collect(),
        more_width: 40,
        menu_width: 80,
        row_height: 24,
    };
    let chord = Shortcut::new('k', false).unwrap();
    t.widgets.bind_shortcut(ControlId(2), chord).unwrap();
    (t, spec, nodes, chord)
}

#[test]
fn toolbar_more_opens_inside_a_dialog_and_command_returns_to_that_dialog() {
    let mut base = Test::new();
    let dialog = base.add(None, Widget::Overlay(OverlayKind::Dialog), false);
    let (mut t, spec, _, _) = prepare_three_commands(base, Some(dialog));
    let (bar, more) = (spec.root, spec.more);
    t.widgets.bind_toolbar(&t.scene, spec).unwrap();
    t.widgets.open_overlay(&mut t.scene, dialog).unwrap();
    toolbar_width(&mut t, bar, 120);
    t.scene.set_focus(Some(more)).unwrap();
    assert_eq!(t.enter(), None);
    let menu = t.scene.modal_root().unwrap();
    assert_ne!(menu, dialog);
    t.key(Key::Down);
    assert!(
        matches!(t.enter(), Some(WidgetMessage::Control(event)) if event.control == ControlId(3))
    );
    assert_eq!(t.scene.modal_root(), Some(dialog));
    assert!(t.scene.widget_clip(menu).is_none());
    assert_eq!(t.scene.focus(), Some(more));
}

#[test]
fn anchored_popup_moves_its_strip_before_repositioning_open_more() {
    let mut base = Test::new();
    let trigger = base.add(None, button(10), true);
    let far = RectPx {
        left: 140,
        right: 170,
        top: 10,
        bottom: 30,
    };
    base.scene.set_bounds(trigger, far).unwrap();
    let popup = base.add(None, Widget::Overlay(OverlayKind::Popup), false);
    let (mut t, spec, _, _) = prepare_three_commands(base, Some(popup));
    let (strip, more, alias) = (spec.root, spec.more, spec.items[0].overflow);
    let menu = *t.widgets.menu_buttons.get(&more).unwrap();
    t.place(popup, OverlayPlacement::Anchor(trigger), &[strip]);
    t.widgets.bind_toolbar(&t.scene, spec).unwrap();
    t.widgets.open_overlay(&mut t.scene, popup).unwrap();
    t.scene.set_focus(Some(more)).unwrap();
    assert_eq!(t.enter(), None);
    assert_eq!(t.scene.modal_root(), Some(menu));
    t.scene.set_focus(Some(alias)).unwrap();
    let before = t.scene.widget_clip(menu).unwrap();
    t.scene.reflow(|scene| {
        scene
            .set_bounds(
                trigger,
                RectPx {
                    left: 4,
                    right: 34,
                    ..far
                },
            )
            .unwrap();
        scene.set_viewport(RectPx { right: 95, ..VIEW }).unwrap();
        t.widgets.reflow_overlays(scene, 1.).unwrap();
    });
    assert_eq!(t.scene.modal_root(), Some(menu));
    assert_eq!(t.scene.focus(), Some(alias));
    assert!(t.scene.widget_clip(menu).unwrap().right < before.left);
    t.key(Key::Escape);
    assert_eq!(t.scene.modal_root(), Some(popup));
    assert_eq!(t.scene.focus(), Some(more));
}

#[test]
fn an_overflow_alias_resolves_the_source_dialog_action() {
    for width in [220, 120] {
        let mut base = Test::new();
        let dialog = base.add(None, Widget::Overlay(OverlayKind::Dialog), false);
        let (mut t, spec, [_, _, accept], _) = prepare_three_commands(base, Some(dialog));
        let (bar, more, alias) = (spec.root, spec.more, spec.items[2].overflow);
        t.widgets.bind_toolbar(&t.scene, spec).unwrap();
        t.widgets
            .bind_dialog_button(&t.scene, dialog, accept, DialogOutcome::Accepted)
            .unwrap();
        t.widgets.open_overlay(&mut t.scene, dialog).unwrap();
        toolbar_width(&mut t, bar, width);
        if width == 120 {
            t.scene.set_focus(Some(more)).unwrap();
            assert_eq!(t.enter(), None);
            t.scene.set_focus(Some(alias)).unwrap();
        } else {
            t.scene.set_focus(Some(accept)).unwrap();
        }
        assert_eq!(
            t.enter(),
            Some(WidgetMessage::DialogResolved {
                node: dialog,
                outcome: DialogOutcome::Accepted
            })
        );
        assert_eq!(t.scene.modal_root(), None);
    }
}

#[cfg(all(
    target_os = "macos",
    feature = "macos-native-shell-experiment",
    feature = "accessibility"
))]
#[test]
fn resize_repositions_the_dialog_and_its_open_more_before_pruning() {
    use crate::{
        desktop::{NativeWidgetFrame, SceneWindow, WidgetWindow},
        raster::ExtentPx,
    };
    use accesskit::{Action, ActionRequest, NodeId as AxId, TreeId};
    let mut base = Test::new();
    let dialog = base.add(None, Widget::Overlay(OverlayKind::Dialog), false);
    let (mut t, spec, _, _) = prepare_three_commands(base, Some(dialog));
    let (bar, more, menu) = (
        spec.root,
        spec.more,
        *t.widgets.menu_buttons.get(&spec.more).unwrap(),
    );
    t.place(dialog, OverlayPlacement::Center, &[bar]);
    t.widgets.bind_toolbar(&t.scene, spec).unwrap();
    t.widgets.open_overlay(&mut t.scene, dialog).unwrap();
    let mut frame = NativeWidgetFrame::new(WidgetWindow {
        view: SceneWindow {
            options: Default::default(),
            scene: t.scene,
            layout: None,
            background: Theme::default().workspace,
        },
        widgets: t.widgets,
    })
    .unwrap();
    let size = |width| ExtentPx { width, height: 180 };
    frame.resize(size(240), 1.).unwrap();
    frame
        .input(Input::WindowFocused { focused: true }, false)
        .unwrap();
    frame.accessibility_action(ActionRequest {
        action: Action::Click,
        target_node: AxId(more.a11y_number()),
        target_tree: TreeId::ROOT,
        data: None,
    });
    let bounds = |frame: &mut NativeWidgetFrame, node: NodeId| {
        frame
            .accessibility_tree()
            .unwrap()
            .nodes
            .into_iter()
            .find_map(|(id, n)| {
                (id == AxId(node.a11y_number()))
                    .then(|| n.bounds())
                    .flatten()
            })
    };
    assert!(bounds(&mut frame, menu).unwrap().x0 > 82.);
    frame.resize(size(82), 1.).unwrap();
    assert!(bounds(&mut frame, menu).is_some());
    frame
        .input(
            Input::Key {
                key: Key::Escape,
                phase: Phase::Pressed,
            },
            false,
        )
        .unwrap();
    assert!(bounds(&mut frame, dialog).is_some());
    assert!(bounds(&mut frame, menu).is_none());
}

#[test]
fn an_unrelated_modal_preserves_the_displaced_toolbar_opener() {
    for (widths, final_width) in [
        (&[120][..], 120),
        (&[220][..], 220),
        (&[220, 120][..], 120),
        (&[220, 120, 190][..], 190),
    ] {
        let (mut t, bar, more, [_, middle, _], _) = three_commands();
        toolbar_width(&mut t, bar, 220);
        t.scene.set_focus(Some(middle)).unwrap();
        toolbar_width(&mut t, bar, 120);
        assert_eq!(t.scene.focus(), Some(more));
        let dialog = t.add(None, Widget::Overlay(OverlayKind::Dialog), false);
        let close = t.add(Some(dialog), button(5), true);
        t.place(dialog, OverlayPlacement::Center, &[close]);
        t.widgets.open_overlay(&mut t.scene, dialog).unwrap();
        for &width in widths {
            toolbar_width(&mut t, bar, width);
            assert_eq!(t.scene.focus(), Some(close));
        }
        t.widgets.close_overlay(&mut t.scene, dialog).unwrap();
        assert_eq!(
            t.scene.focus(),
            Some(if final_width == 120 { more } else { middle })
        );
        toolbar_width(&mut t, bar, 220);
        assert_eq!(t.scene.focus(), Some(middle));
    }
}

#[test]
fn a_temporarily_disabled_toolbar_opener_returns_to_more_after_it_overflows_again() {
    use crate::controls::ControlAction;
    let (mut t, bar, more, [_, middle, _], _) = three_commands();
    toolbar_width(&mut t, bar, 220);
    t.scene.set_focus(Some(middle)).unwrap();
    toolbar_width(&mut t, bar, 120);
    assert_eq!(t.scene.focus(), Some(more));
    // Open the dialog from the direct command after it returns from More.
    toolbar_width(&mut t, bar, 190);
    assert_eq!(t.scene.focus(), Some(middle));
    let dialog = t.add(None, Widget::Overlay(OverlayKind::Dialog), false);
    let close = t.add(Some(dialog), button(5), true);
    t.place(dialog, OverlayPlacement::Center, &[close]);
    t.widgets.open_overlay(&mut t.scene, dialog).unwrap();
    toolbar_width(&mut t, bar, 190);
    t.widgets
        .perform(&mut t.scene, ControlId(2), ControlAction::SetEnabled(false))
        .unwrap();
    toolbar_width(&mut t, bar, 120);
    t.widgets
        .perform(&mut t.scene, ControlId(2), ControlAction::SetEnabled(true))
        .unwrap();
    assert_eq!(t.scene.focus(), Some(close));
    t.widgets.close_overlay(&mut t.scene, dialog).unwrap();
    assert_eq!(t.scene.focus(), Some(more));
    toolbar_width(&mut t, bar, 190);
    assert_eq!(t.scene.focus(), Some(middle));
}

#[test]
fn a_disabled_or_retired_direct_opener_cannot_restore_focus_through_more() {
    use crate::controls::ControlAction;
    for retire in [false, true] {
        let (mut t, bar, more, [_, middle, _], _) = three_commands();
        toolbar_width(&mut t, bar, 190);
        t.scene.set_focus(Some(middle)).unwrap();
        let dialog = t.add(None, Widget::Overlay(OverlayKind::Dialog), false);
        let close = t.add(Some(dialog), button(5), true);
        t.place(dialog, OverlayPlacement::Center, &[close]);
        t.widgets.open_overlay(&mut t.scene, dialog).unwrap();
        if !retire {
            t.widgets
                .perform(&mut t.scene, ControlId(2), ControlAction::SetEnabled(false))
                .unwrap();
        }
        toolbar_width(&mut t, bar, 120);
        assert!(t.scene.widget_clip(more).is_some());
        if retire {
            t.scene.remove(middle).unwrap();
            // The opener was still enabled when retired. Hiding the dialog
            // also makes the scene exit implicitly, before widget reconciliation.
            t.scene.set_visible(dialog, false).unwrap();
        } else {
            t.widgets.close_overlay(&mut t.scene, dialog).unwrap();
        }
        assert_eq!(t.scene.modal_root(), None);
        assert_eq!(t.scene.focus(), None);
    }
}

#[test]
fn disclosure_and_toolbar_reject_conflicting_visibility_in_both_orders() {
    for disclosure_first in [false, true] {
        let (mut t, spec, [body, _, _], _) = prepare_three_commands(Test::new(), None);
        let id = ControlId(5);
        t.add(
            None,
            Widget::Control {
                id,
                label: "Disclosure".into(),
                skin: None,
                spec: ControlSpec {
                    enabled: true,
                    kind: ControlKind::Disclosure { expanded: false },
                },
            },
            true,
        );
        if disclosure_first {
            t.widgets
                .bind_disclosure_content(&mut t.scene, id, body)
                .unwrap();
            assert!(t.widgets.bind_toolbar(&t.scene, spec).is_err());
            assert!(t.scene.widget_clip(body).is_none());
        } else {
            t.widgets.bind_toolbar(&t.scene, spec).unwrap();
            assert!(
                t.widgets
                    .bind_disclosure_content(&mut t.scene, id, body)
                    .is_err()
            );
            assert!(t.scene.widget_clip(body).is_some());
        }
    }
}

fn toolbar_width(t: &mut Test, bar: NodeId, width: i32) {
    t.scene
        .set_bounds(
            bar,
            RectPx {
                bottom: 30,
                right: width,
                ..VIEW
            },
        )
        .unwrap();
    t.widgets.reflow_overlays(&mut t.scene, 1.).unwrap();
}

#[test]
fn closed_overflow_restores_the_displaced_command_not_the_last_item() {
    let (mut t, bar, more, [_, middle, _], _) = three_commands();
    toolbar_width(&mut t, bar, 220);
    t.scene.set_focus(Some(middle)).unwrap();
    toolbar_width(&mut t, bar, 120);
    assert_eq!(t.scene.focus(), Some(more));
    toolbar_width(&mut t, bar, 190);
    assert_eq!(
        t.scene.focus(),
        Some(middle),
        "restore as soon as the middle command fits, even while More remains"
    );
    assert!(t.scene.widget_clip(more).is_some());
    toolbar_width(&mut t, bar, 220);
    assert_eq!(t.scene.focus(), Some(middle));
}

#[test]
fn toolbar_remembers_the_displaced_command_after_more_is_cancelled() {
    let (mut t, bar, more, [_, middle, _], _) = three_commands();
    toolbar_width(&mut t, bar, 220);
    t.scene.set_focus(Some(middle)).unwrap();
    toolbar_width(&mut t, bar, 120);
    assert_eq!(t.scene.focus(), Some(more));
    t.enter();
    assert!(t.scene.modal_root().is_some());
    toolbar_width(&mut t, bar, 120);
    t.key(Key::Escape);
    assert_eq!(t.scene.modal_root(), None);
    assert_eq!(t.scene.focus(), Some(more));
    toolbar_width(&mut t, bar, 220);
    assert_eq!(t.scene.focus(), Some(middle));
}

#[test]
fn toolbar_overflow_shortcut_preserves_the_same_modal_scope() {
    let (mut t, bar, _, [_, middle, _], shortcut) = three_commands();
    toolbar_width(&mut t, bar, 220);
    t.scene.set_modal(Some(bar)).unwrap();
    for width in [220, 120] {
        toolbar_width(&mut t, bar, width);
        assert!(
            matches!(t.key(Key::Command(shortcut)), Some(WidgetMessage::Control(event)) if event.node == middle && event.control == ControlId(2))
        );
    }
}

#[test]
fn managed_preflight_detects_real_overlay_and_toolbar_geometry_writers() {
    let (mut t, bar, _, [first, _, _], _) = three_commands();
    let dialog = t.add(None, Widget::Overlay(OverlayKind::Dialog), false);
    let child = t.add(Some(dialog), button(6), true);
    t.place(dialog, OverlayPlacement::Center, &[child]);
    for node in [first, child, dialog] {
        let outer = MeasuredLayout::measure(&LayoutNode::Leaf {
            node,
            preferred: LogicalSize {
                width: 60,
                height: 20,
            },
        })
        .unwrap();
        assert!(
            matches!(t.widgets.validate_layout_owners(&t.scene, Some(&outer)), Err(WidgetError::DuplicateNode { node: duplicate }) if duplicate == node)
        );
    }
    let valid = MeasuredLayout::measure(&LayoutNode::Leaf {
        node: bar,
        preferred: LogicalSize {
            width: 220,
            height: 28,
        },
    })
    .unwrap();
    t.widgets
        .validate_layout_owners(&t.scene, Some(&valid))
        .unwrap();
}

#[cfg(feature = "text-widgets")]
#[test]
fn submit_and_menu_bindings_reject_the_second_role_without_changing_the_first() {
    for submit_first in [true, false] {
        let mut t = Test::new();
        let trigger = t.add(None, button(1), true);
        t.scene
            .set_bounds(trigger, RectPx { bottom: 28, ..VIEW })
            .unwrap();
        let field = t
            .scene
            .insert(NodeSpec {
                parent: None,
                bounds: RectPx {
                    top: 30,
                    bottom: 56,
                    ..VIEW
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
        t.widgets
            .bind_managed(
                &t.scene,
                field,
                Widget::TextField(Box::new(
                    crate::widgets::TextField::new(Default::default(), String::new()).unwrap(),
                )),
            )
            .unwrap();
        let menu = t.add(None, Widget::Overlay(OverlayKind::Menu), false);
        let item = t.add(Some(menu), button(2), true);
        t.place(menu, OverlayPlacement::Anchor(trigger), &[item]);
        let bind_submit = |t: &mut Test| {
            t.widgets
                .bind_text_submit(&mut t.scene, field, Some(ControlId(1)))
        };
        let bind_menu = |t: &mut Test| t.widgets.bind_menu_button(&t.scene, trigger, menu);
        if submit_first {
            bind_submit(&mut t).unwrap();
            assert!(bind_menu(&mut t).is_err());
            t.scene.set_focus(Some(field)).unwrap();
            assert!(
                matches!(t.key(Key::Enter), Some(WidgetMessage::Control(event)) if event.control == ControlId(1))
            );
        } else {
            bind_menu(&mut t).unwrap();
            assert!(bind_submit(&mut t).is_err());
            t.scene.set_focus(Some(trigger)).unwrap();
            assert_eq!(t.enter(), None);
            assert_eq!(t.scene.modal_root(), Some(menu));
        }
    }
}

#[test]
fn closed_overflow_shortcuts_require_a_live_visible_toolbar_and_no_unrelated_modal() {
    let (mut t, bar, _, [_, middle, _], shortcut) = three_commands();
    toolbar_width(&mut t, bar, 120);
    let chord = Key::Command(shortcut);
    assert!(
        matches!(t.key(chord), Some(WidgetMessage::Control(event)) if event.node == middle && event.control == ControlId(2))
    );
    assert_eq!(
        t.send(Input::Key {
            key: chord,
            phase: Phase::Released
        }),
        None
    );
    let id = ControlId(2);
    let enable = |t: &mut Test, enabled| {
        t.widgets
            .perform(
                &mut t.scene,
                id,
                crate::controls::ControlAction::SetEnabled(enabled),
            )
            .unwrap()
    };
    enable(&mut t, false);
    assert_eq!(t.key(chord), None);
    enable(&mut t, true);
    let unrelated = t.add(None, Widget::Overlay(OverlayKind::Dialog), false);
    let close = t.add(Some(unrelated), button(5), true);
    t.place(unrelated, OverlayPlacement::Center, &[close]);
    t.widgets.open_overlay(&mut t.scene, unrelated).unwrap();
    assert_eq!(t.key(chord), None);
    t.widgets.close_overlay(&mut t.scene, unrelated).unwrap();
    t.scene.set_visible(bar, false).unwrap();
    assert_eq!(t.key(chord), None);
}

#[test]
fn a_removed_overlay_child_leaves_an_empty_slot_on_reflow() {
    let mut t = Test::new();
    let origin = t.add(None, button(1), true);
    let dialog = t.add(None, Widget::Overlay(OverlayKind::Dialog), false);
    let removed = t.add(Some(dialog), button(2), true);
    let survivor = t.add(Some(dialog), button(3), true);
    t.place(dialog, OverlayPlacement::Center, &[removed, survivor]);
    t.scene.set_focus(Some(origin)).unwrap();
    t.widgets.open_overlay(&mut t.scene, dialog).unwrap();
    t.scene.set_focus(Some(survivor)).unwrap();
    t.scene.remove(removed).unwrap();
    t.widgets.reflow_overlays(&mut t.scene, 1.25).unwrap();
    assert_eq!(t.scene.focus(), Some(survivor));
    assert!(t.scene.widget_clip(removed).is_none());
    assert!(t.scene.widget_clip(survivor).is_some());
    t.widgets.close_overlay(&mut t.scene, dialog).unwrap();
    assert_eq!(t.scene.focus(), Some(origin));
}

#[test]
fn activating_an_open_menu_alias_after_its_source_is_removed_is_a_noop() {
    let mut t = Test::new();
    let source = t.add(None, button(1), true);
    let opener = t.add(None, button(2), true);
    t.scene
        .set_bounds(opener, RectPx { bottom: 24, ..VIEW })
        .unwrap();
    let menu = t.add(None, Widget::Overlay(OverlayKind::Menu), false);
    let alias = t.add(Some(menu), Widget::CommandItem { id: ControlId(1) }, true);
    let live = t.add(Some(menu), button(3), true);
    t.place(menu, OverlayPlacement::Anchor(opener), &[alias, live]);
    t.widgets.open_overlay(&mut t.scene, menu).unwrap();
    t.scene.set_focus(Some(alias)).unwrap();
    t.scene.remove(source).unwrap();
    assert_eq!(t.enter(), None);
    t.scene.set_focus(Some(live)).unwrap();
    t.key(Key::Up);
    assert_eq!(t.scene.focus(), Some(live));
    t.key(Key::Tab(crate::scene::FocusDirection::Forward));
    assert_eq!(t.scene.focus(), Some(live));
    assert_eq!(t.scene.modal_root(), Some(menu));
}

#[test]
fn removing_a_toolbar_command_removes_its_alias_and_does_not_reserve_overflow_width() {
    let mut t = Test::new();
    let bar = t.add(
        None,
        Widget::Group {
            kind: GroupKind::Toolbar,
            label: "Commands".into(),
        },
        true,
    );
    t.scene
        .set_bounds(
            bar,
            RectPx {
                right: 130,
                bottom: 28,
                ..VIEW
            },
        )
        .unwrap();
    let removed = t.add(Some(bar), button(1), true);
    let survivor = t.add(Some(bar), button(2), true);
    let more = t.add(Some(bar), button(3), true);
    let menu = t.add(None, Widget::Overlay(OverlayKind::Menu), false);
    let gone = t.add(Some(menu), Widget::CommandItem { id: ControlId(1) }, true);
    let remaining = t.add(Some(menu), Widget::CommandItem { id: ControlId(2) }, true);
    t.place(menu, OverlayPlacement::Anchor(more), &[gone, remaining]);
    t.widgets.bind_menu_button(&t.scene, more, menu).unwrap();
    t.widgets
        .bind_toolbar(
            &t.scene,
            ToolbarSpec {
                root: bar,
                more,
                items: vec![
                    ToolbarItem {
                        button: removed,
                        overflow: gone,
                        width: 90,
                    },
                    ToolbarItem {
                        button: survivor,
                        overflow: remaining,
                        width: 90,
                    },
                ],
                more_width: 40,
                menu_width: 90,
                row_height: 24,
            },
        )
        .unwrap();
    t.widgets.reflow_overlays(&mut t.scene, 1.).unwrap();
    assert!(t.scene.widget_clip(more).is_some());
    t.scene.set_focus(Some(more)).unwrap();
    t.enter();
    assert_eq!(t.scene.modal_root(), Some(menu));
    t.scene.remove(removed).unwrap();
    t.widgets.reflow_overlays(&mut t.scene, 1.).unwrap();
    assert_eq!(t.scene.modal_root(), None);
    assert!(t.scene.widget_clip(gone).is_none());
    assert!(t.scene.widget_clip(more).is_none());
    assert!(t.scene.widget_clip(survivor).is_some());
}

fn menu_bar_heading(t: &mut Test, id: u32, x: i32) -> NodeId {
    let heading = t.add(None, button(id), true);
    t.scene
        .set_bounds(
            heading,
            RectPx {
                left: x,
                top: 0,
                right: x + 40,
                bottom: 24,
            },
        )
        .unwrap();
    heading
}

fn menu_bar_panel(t: &mut Test, heading: NodeId, row: Widget) -> (NodeId, NodeId) {
    let menu = t.add(None, Widget::Overlay(OverlayKind::Menu), false);
    let row = t.add(Some(menu), row, true);
    t.place(menu, OverlayPlacement::Anchor(heading), &[row]);
    t.widgets.bind_menu_button(&t.scene, heading, menu).unwrap();
    (menu, row)
}

fn menu_with_floating_panel(
    t: &mut Test,
    trigger: NodeId,
    placement: OverlayPlacement,
) -> (NodeId, FloatingPanel) {
    let menu = t.add(None, Widget::Overlay(OverlayKind::Menu), false);
    let leaf = t.add(
        Some(menu),
        Widget::Label {
            text: String::new(),
        },
        true,
    );
    t.place(menu, placement, &[leaf]);
    t.widgets.bind_menu_button(&t.scene, trigger, menu).unwrap();
    let panel = FloatingPanel::install(
        &mut t.scene,
        &mut t.widgets,
        Some(menu),
        FloatingPanelSpec {
            title: "Inspector".into(),
            position: [0, 0],
            size: LogicalSize {
                width: 60,
                height: 25,
            },
            resize_minimum: None,
        },
    )
    .unwrap();
    (menu, panel)
}

fn assert_floating_title_focused(t: &mut Test, panel: FloatingPanel) {
    let bounds = t
        .scene
        .widget_clip(panel.root())
        .expect("floating panel was laid out");
    let title = t
        .scene
        .hit_test(PointPx {
            x: bounds.left + 1,
            y: bounds.top + 1,
        })
        .expect("floating title is hit-testable");
    assert_eq!(
        t.scene.widget_spec(title).unwrap().parent,
        Some(panel.root())
    );
    assert_eq!(t.scene.focus(), Some(title));
}

fn menu_bar_move(t: &mut Test, x: i32, y: i32) {
    t.send(Input::PointerMoved {
        position: PointPx { x, y },
    });
}

#[test]
fn menu_bar_hover_replaces_only_its_branch_and_does_not_retarget_clicks() {
    let mut t = Test::new();
    let first = menu_bar_heading(&mut t, 1, 0);
    let disabled = menu_bar_heading(&mut t, 2, 44);
    let last = menu_bar_heading(&mut t, 3, 88);
    let independent = menu_bar_heading(&mut t, 4, 132);
    let (first_menu, branch) = menu_bar_panel(&mut t, first, button(5));
    menu_bar_panel(&mut t, disabled, button(6));
    let (last_menu, last_row) = menu_bar_panel(&mut t, last, button(7));
    menu_bar_panel(&mut t, independent, button(8));
    let sub = t.add(None, Widget::Overlay(OverlayKind::Menu), false);
    let sub_row = t.add(Some(sub), button(9), true);
    t.place(sub, OverlayPlacement::Side(branch), &[sub_row]);
    t.widgets.bind_menu_button(&t.scene, branch, sub).unwrap();
    t.widgets
        .bind_menu_bar(&t.scene, &[first, disabled, last])
        .unwrap();
    t.widgets
        .perform(
            &mut t.scene,
            ControlId(2),
            crate::controls::ControlAction::SetEnabled(false),
        )
        .unwrap();

    menu_bar_move(&mut t, 12, 10);
    assert_eq!(t.scene.modal_root(), None);
    for phase in [Phase::Pressed, Phase::Released] {
        assert!(
            t.send(Input::PointerButton {
                button: PointerButton::Primary,
                phase
            })
            .is_none()
        );
    }
    assert_eq!(t.scene.modal_root(), Some(first_menu));
    t.key(Key::Right);
    assert_eq!(t.scene.modal_root(), Some(sub));
    menu_bar_move(&mut t, 144, 10);
    menu_bar_move(&mut t, 56, 10);
    assert_eq!(t.scene.modal_root(), Some(sub));

    let row = t.scene.widget_clip(sub_row).unwrap();
    menu_bar_move(&mut t, row.left + 1, row.top + 1);
    t.send(Input::PointerButton {
        button: PointerButton::Primary,
        phase: Phase::Pressed,
    });
    menu_bar_move(&mut t, 100, 10);
    assert_eq!(t.scene.modal_root(), Some(sub)); // The row still owns pointer capture.
    assert!(
        t.send(Input::PointerButton {
            button: PointerButton::Primary,
            phase: Phase::Released
        })
        .is_none()
    );
    menu_bar_move(&mut t, 101, 10);
    assert_eq!(t.scene.modal_root(), Some(last_menu));
    assert_eq!(t.scene.focus(), Some(last_row));
    assert_eq!(t.scene.widget_clip(first_menu), None);
    assert_eq!(t.scene.widget_clip(sub), None);
    assert_eq!(t.scene.hit_test(PointPx { x: 12, y: 10 }), None);

    t.key(Key::Left);
    assert_eq!(t.scene.modal_root(), Some(first_menu));
    menu_bar_move(&mut t, 102, 10);
    assert_eq!(t.scene.modal_root(), Some(first_menu)); // Still in the same heading.
    menu_bar_move(&mut t, 180, 10);
    menu_bar_move(&mut t, 102, 10);
    assert_eq!(t.scene.modal_root(), Some(last_menu));
    t.scene.remove(first).unwrap();
    t.key(Key::Escape);
    assert_eq!(t.scene.modal_root(), None);
    assert_eq!(t.scene.focus(), Some(last));

    t.key(Key::Down);
    assert_eq!(t.scene.modal_root(), Some(last_menu));
    menu_bar_move(&mut t, 144, 10);
    assert!(matches!(
        t.send(Input::PointerButton { button: PointerButton::Primary, phase: Phase::Pressed }),
        Some(WidgetMessage::OverlayDismissed { node, kind: OverlayKind::Menu }) if node == last_menu
    ));
    t.send(Input::PointerButton {
        button: PointerButton::Primary,
        phase: Phase::Released,
    });
    assert_eq!(t.scene.modal_root(), None); // The dismissal press never reached the other trigger.
    assert_eq!(t.scene.focus(), Some(last));
}

#[test]
fn menu_bar_keyboard_wraps_in_binding_order_and_submenus_take_precedence() {
    let mut t = Test::new();
    let file = menu_bar_heading(&mut t, 1, 0);
    let edit = menu_bar_heading(&mut t, 2, 44);
    let view = menu_bar_heading(&mut t, 3, 88);
    let help = menu_bar_heading(&mut t, 4, 132);
    t.add(None, button(6), true);
    let (file_menu, branch) = menu_bar_panel(&mut t, file, button(5));
    let (edit_menu, edit_row) =
        menu_bar_panel(&mut t, edit, Widget::CommandItem { id: ControlId(6) });
    menu_bar_panel(&mut t, view, button(7));
    menu_bar_panel(&mut t, help, button(8));
    let sub = t.add(None, Widget::Overlay(OverlayKind::Menu), false);
    let sub_row = t.add(Some(sub), button(9), true);
    t.place(sub, OverlayPlacement::Side(branch), &[sub_row]);
    t.widgets.bind_menu_button(&t.scene, branch, sub).unwrap();
    t.widgets
        .bind_menu_bar(&t.scene, &[file, help, view, edit])
        .unwrap();
    t.widgets
        .perform(
            &mut t.scene,
            ControlId(4),
            crate::controls::ControlAction::SetEnabled(false),
        )
        .unwrap();
    t.scene.set_visible(view, false).unwrap();

    t.scene.set_focus(Some(file)).unwrap();
    assert!(t.key(Key::Down).is_none());
    assert_eq!(t.scene.modal_root(), Some(file_menu));
    assert_eq!(t.scene.focus(), Some(branch));
    t.key(Key::Right);
    assert_eq!(t.scene.modal_root(), Some(sub));
    assert_eq!(t.scene.focus(), Some(sub_row));
    t.key(Key::Left);
    assert_eq!(t.scene.modal_root(), Some(file_menu));
    assert_eq!(t.scene.focus(), Some(branch));
    t.key(Key::Left);
    assert_eq!(t.scene.modal_root(), Some(edit_menu));
    assert_eq!(t.scene.focus(), Some(edit_row));
    t.key(Key::Right);
    assert_eq!(t.scene.modal_root(), Some(file_menu));
    t.key(Key::Right);
    t.key(Key::Right); // No child to open; cross the bar instead.
    assert_eq!(t.scene.modal_root(), Some(edit_menu));
    assert_eq!(t.scene.widget_clip(sub), None);
    assert!(matches!(
        t.enter(),
        Some(WidgetMessage::Control(event)) if event.node == edit_row && event.control == ControlId(6)
    ));
    assert_eq!(t.scene.modal_root(), None);
    assert_eq!(t.scene.focus(), Some(edit));
}

#[test]
fn menu_bar_switch_focuses_the_destination_floating_title() {
    let mut t = Test::new();
    let first = menu_bar_heading(&mut t, 1, 0);
    let second = menu_bar_heading(&mut t, 2, 44);
    let (first_menu, first_row) = menu_bar_panel(&mut t, first, button(3));
    let (second_menu, panel) =
        menu_with_floating_panel(&mut t, second, OverlayPlacement::Anchor(second));
    t.widgets.bind_menu_bar(&t.scene, &[first, second]).unwrap();

    t.scene.set_focus(Some(first)).unwrap();
    t.key(Key::Down);
    assert_eq!(t.scene.modal_root(), Some(first_menu));
    assert_eq!(t.scene.focus(), Some(first_row));
    assert_eq!(t.scene.widget_clip(panel.root()), None);

    t.key(Key::Right);
    assert_eq!(t.scene.modal_root(), Some(second_menu));
    assert_eq!(t.scene.widget_clip(first_menu), None);
    assert_floating_title_focused(&mut t, panel);
    t.key(Key::Escape);
    assert_eq!(t.scene.focus(), Some(second));
}

#[test]
fn submenu_open_focuses_the_floating_title() {
    let mut t = Test::new();
    let heading = menu_bar_heading(&mut t, 1, 0);
    let (menu, branch) = menu_bar_panel(&mut t, heading, button(2));
    let (submenu, panel) = menu_with_floating_panel(&mut t, branch, OverlayPlacement::Side(branch));

    t.scene.set_focus(Some(heading)).unwrap();
    t.enter();
    assert_eq!(t.scene.modal_root(), Some(menu));
    assert_eq!(t.scene.focus(), Some(branch));
    assert_eq!(t.scene.widget_clip(panel.root()), None);

    t.key(Key::Right);
    assert_eq!(t.scene.modal_root(), Some(submenu));
    assert_floating_title_focused(&mut t, panel);
    t.key(Key::Escape);
    assert_eq!(t.scene.modal_root(), Some(menu));
    assert_eq!(t.scene.focus(), Some(branch));
}

#[test]
fn menu_bar_keyboard_cycles_past_unplaceable_headings() {
    let mut t = Test::new();
    let first = menu_bar_heading(&mut t, 1, 0);
    let middle = menu_bar_heading(&mut t, 2, 44);
    let last = menu_bar_heading(&mut t, 3, 88);
    for (heading, bottom) in [(first, 16), (middle, 28), (last, 16)] {
        let bounds = t.scene.widget_bounds(heading).unwrap();
        t.scene
            .set_bounds(heading, RectPx { bottom, ..bounds })
            .unwrap();
    }
    let (first_menu, first_row) = menu_bar_panel(&mut t, first, button(4));
    let (middle_menu, _) = menu_bar_panel(&mut t, middle, button(5));
    let (last_menu, last_row) = menu_bar_panel(&mut t, last, button(6));
    t.widgets
        .bind_menu_bar(&t.scene, &[first, middle, last])
        .unwrap();

    t.scene.set_focus(Some(first)).unwrap();
    t.key(Key::Down);
    assert_eq!(t.scene.modal_root(), Some(first_menu));
    t.scene.reflow(|scene| {
        scene.set_viewport(RectPx { bottom: 32, ..VIEW }).unwrap();
        t.widgets.reflow_overlays(scene, 1.).unwrap();
    });

    // The heading is still live, but the four pixels below it cannot fit a row.
    assert!(t.scene.widget_clip(middle).is_some());
    menu_bar_move(&mut t, 56, 10);
    assert_eq!(t.scene.modal_root(), Some(first_menu));
    assert_eq!(t.scene.focus(), Some(first_row));

    for (key, menu, row) in [
        (Key::Right, last_menu, last_row),
        (Key::Right, first_menu, first_row),
        (Key::Left, last_menu, last_row),
        (Key::Left, first_menu, first_row),
    ] {
        t.key(key);
        assert_eq!(t.scene.modal_root(), Some(menu));
        assert_eq!(t.scene.focus(), Some(row));
        assert_eq!(t.scene.widget_clip(middle_menu), None);
    }

    let bounds = t.scene.widget_bounds(last).unwrap();
    t.scene
        .set_bounds(
            last,
            RectPx {
                bottom: 28,
                ..bounds
            },
        )
        .unwrap();
    for key in [Key::Right, Key::Left] {
        t.key(key);
        assert_eq!(t.scene.modal_root(), Some(first_menu));
        assert_eq!(t.scene.focus(), Some(first_row));
        assert!(!t.scene.widget_spec(middle_menu).unwrap().visible);
        assert!(!t.scene.widget_spec(last_menu).unwrap().visible);
    }
}

#[test]
fn menu_bar_binding_is_atomic_and_leaves_independent_menus_unchanged() {
    let mut t = Test::new();
    let first = menu_bar_heading(&mut t, 1, 0);
    let second = menu_bar_heading(&mut t, 2, 44);
    let unbound = menu_bar_heading(&mut t, 3, 88);
    let (menu, branch) = menu_bar_panel(&mut t, first, button(4));
    menu_bar_panel(&mut t, second, button(5));
    let sub = t.add(None, Widget::Overlay(OverlayKind::Menu), false);
    let sub_row = t.add(Some(sub), button(6), true);
    t.place(sub, OverlayPlacement::Side(branch), &[sub_row]);
    t.widgets.bind_menu_button(&t.scene, branch, sub).unwrap();
    for bad in [
        vec![first, unbound],
        vec![first, first],
        vec![first, branch],
        vec![branch],
    ] {
        assert!(t.widgets.bind_menu_bar(&t.scene, &bad).is_err());
    }
    t.scene.set_focus(Some(first)).unwrap();
    t.key(Key::Down);
    assert_eq!(t.scene.modal_root(), None);
    t.enter();
    assert_eq!(t.scene.modal_root(), Some(menu));
    menu_bar_move(&mut t, 55, 10);
    t.key(Key::Left);
    assert_eq!(t.scene.modal_root(), Some(menu));
    t.key(Key::Escape);
    assert_eq!(t.scene.focus(), Some(first));
    t.widgets.bind_menu_bar(&t.scene, &[first, second]).unwrap();
    assert!(t.widgets.bind_menu_bar(&t.scene, &[second]).is_err());
}
