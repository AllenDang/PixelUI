use super::*;
use crate::{
    controls::{ButtonStyle, ControlId, ControlKind, ControlSpec},
    input::{Input, InputState, Key, Phase, PointerButton, Shortcut},
    layout::LayoutNode,
    scene::{NodeSpec, PointPx, Rgba},
    widgets::{GroupKind, Theme, ToolbarItem, ToolbarSpec, WidgetMessage},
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
