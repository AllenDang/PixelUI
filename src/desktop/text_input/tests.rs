use super::*;
use crate::{
    scene::NodeSpec,
    text::TextOptions,
    widgets::{TextField, Theme, Widget},
};

fn fixture() -> (Panel, NodeId, NodeId) {
    let bounds = RectPx {
        left: 0,
        top: 0,
        right: 200,
        bottom: 80,
    };
    let mut scene = Scene::new(bounds).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let mut insert = |value: &str| {
        let node = scene
            .insert(NodeSpec {
                parent: None,
                bounds,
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
                Widget::TextField(Box::new(
                    TextField::new(TextOptions::default(), value.into()).unwrap(),
                )),
            )
            .unwrap();
        node
    };
    let (a, b) = (insert("A"), insert("B"));
    let view = SceneWindow {
        options: WindowOptions::default(),
        scene,
        layout: None,
        background: Theme::default().workspace,
    };
    let panel = widget_panels(vec![WidgetWindow { view, widgets }])
        .unwrap()
        .pop()
        .unwrap();
    (panel, a, b)
}

fn text(panel: &Panel, node: NodeId) -> &str {
    panel
        .widgets
        .as_ref()
        .unwrap()
        .widgets
        .text_editor(node)
        .unwrap()
        .text()
}

#[test]
fn a_guard_installed_during_a_stepper_press_blocks_release_without_disturbing_the_mark() {
    use crate::{
        controls::{ControlId, ControlKind, ControlSpec, SteppedValue},
        input::{Phase, PointerButton},
    };
    let (mut panel, field, _) = fixture();
    let scene = &mut panel.model.scene;
    let bounds = RectPx {
        left: 120,
        top: 0,
        right: 200,
        bottom: 32,
    };
    let button = scene
        .insert(NodeSpec {
            parent: None,
            bounds,
            hit_testable: true,
            focusable: false,
            visible: true,
            fill: Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            },
        })
        .unwrap();
    let id = ControlId(77);
    let widgets = &mut panel.widgets.as_mut().unwrap().widgets;
    let kind = ControlKind::Stepper(SteppedValue {
        min: 0,
        max: 20,
        step: 10,
        value: 10,
    });
    widgets
        .bind(
            scene,
            button,
            Widget::Control {
                id,
                label: "Counter".into(),
                skin: None,
                spec: ControlSpec {
                    kind,
                    enabled: true,
                },
            },
        )
        .unwrap();
    panel
        .apply_input(Input::WindowFocused { focused: true })
        .unwrap();
    panel.model.scene.set_focus(Some(field)).unwrap();
    panel.widgets.as_mut().unwrap().ime.focus(Some(field));
    panel.editor_ime(Ime::Enabled);
    panel.editor_ime(Ime::Preedit("候選".into(), None));
    panel
        .apply_input(Input::PointerMoved {
            position: PointPx { x: 195, y: 16 },
        })
        .unwrap();
    let primary = |phase| Input::PointerButton {
        button: PointerButton::Primary,
        phase,
    };
    for clear_before_release in [false, true] {
        panel.apply_input(primary(Phase::Pressed)).unwrap();
        assert_eq!(panel.model.scene.capture_owner(), Some(button));
        let state = panel.widgets.as_mut().unwrap();
        assert!(state.pending.is_none());
        state
            .widgets
            .set_text_action_guards(&mut panel.model.scene, field, &[id])
            .unwrap();
        assert_eq!(panel.model.scene.capture_owner(), None);
        if clear_before_release {
            state
                .widgets
                .set_text_action_guards(&mut panel.model.scene, field, &[])
                .unwrap();
        }
        panel.apply_input(primary(Phase::Released)).unwrap();
        let state = panel.widgets.as_mut().unwrap();
        assert_eq!(state.widgets.state(id).unwrap().kind, kind);
        assert!(state.pending.is_none());
        state
            .widgets
            .set_text_action_guards(&mut panel.model.scene, field, &[])
            .unwrap();
    }
    assert_eq!(panel.model.scene.focus(), Some(field));
    assert!(
        panel
            .widgets
            .as_ref()
            .unwrap()
            .widgets
            .text_field(field)
            .unwrap()
            .composing()
    );
    panel.apply_input(primary(Phase::Pressed)).unwrap();
    panel.apply_input(primary(Phase::Released)).unwrap();
    assert!(panel.widgets.as_mut().unwrap().pending.take().is_some());
}

#[test]
fn primary_release_ends_text_drag_even_when_secondary_still_holds_capture() {
    let (mut panel, _, field) = fixture();
    panel
        .widgets
        .as_mut()
        .unwrap()
        .widgets
        .edit_text(
            &mut panel.model.scene,
            field,
            Edit::ReplaceAll("some selection text here"),
        )
        .unwrap();
    panel
        .apply_input(Input::WindowFocused { focused: true })
        .unwrap();
    let moved = |x| Input::PointerMoved {
        position: PointPx { x, y: 20 },
    };
    let button = |button, phase| Input::PointerButton { button, phase };
    panel.apply_input(moved(12)).unwrap();
    panel
        .apply_input(button(PointerButton::Primary, Phase::Pressed))
        .unwrap();
    assert!(panel.widgets.as_ref().unwrap().ime.drag.is_some());
    panel
        .apply_input(button(PointerButton::Secondary, Phase::Pressed))
        .unwrap();
    panel
        .apply_input(button(PointerButton::Primary, Phase::Released))
        .unwrap();
    assert_eq!(panel.model.scene.capture_owner(), Some(field));
    let selection = |panel: &Panel| {
        panel
            .widgets
            .as_ref()
            .unwrap()
            .widgets
            .text_editor(field)
            .unwrap()
            .selection()
    };
    let before = selection(&panel);
    panel.apply_input(moved(130)).unwrap();
    assert_eq!(selection(&panel), before);
    assert!(panel.widgets.as_ref().unwrap().ime.drag.is_none());
}

#[cfg(feature = "desktop-services")]
#[test]
fn cut_requires_acceptance_and_the_original_editor_selection() {
    use crate::{
        desktop::{Capabilities, DesktopAccess, DesktopError, DesktopEvent},
        text::{ClipboardAction, ClipboardWrite, PendingClipboardWrite, TextClipboard},
    };
    struct Sink(Option<PendingClipboardWrite>);
    impl TextClipboard for Sink {
        type Error = DesktopError;
        fn read_text(&mut self) -> Result<Option<String>, DesktopError> {
            unreachable!()
        }
        fn write_text(&mut self, _: &str) -> Result<(), DesktopError> {
            unreachable!("cut must request a receipt")
        }
        fn publish_text(&mut self, value: &str) -> Result<ClipboardWrite, DesktopError> {
            assert_eq!(value, "保留");
            let (write, ticket) = ClipboardWrite::pending();
            self.0 = Some(ticket);
            Ok(write)
        }
    }
    fn access(
        clipboard: Option<&mut dyn TextClipboard<Error = DesktopError>>,
    ) -> DesktopAccess<'_> {
        DesktopAccess {
            capabilities: Capabilities {
                text_clipboard: true,
                file_drop: false,
                file_dialog_options: false,
            },
            clipboard,
            dialog: None,
            new_window: None,
            screen_color: Default::default(),
            can_request: true,
        }
    }
    for (accept, move_selection, supersede) in [
        (false, false, false),
        (true, true, false),
        (true, false, false),
        (true, false, true),
    ] {
        let (mut panel, field, _) = fixture();
        panel
            .apply_input(Input::WindowFocused { focused: true })
            .unwrap();
        panel.model.scene.set_focus(Some(field)).unwrap();
        let state = panel.widgets.as_mut().unwrap();
        for edit in [
            Edit::ReplaceAll("保留"),
            Edit::Select(Selection {
                anchor: 0,
                caret: "保留".len(),
            }),
        ] {
            state
                .widgets
                .edit_text(&mut panel.model.scene, field, edit)
                .unwrap();
        }
        state.ime.clipboard = Some((field, ClipboardAction::Cut));
        let mut sink = Sink(None);
        let mut events = Vec::new();
        let mut dispatch = |panel: &mut Panel, mut access: DesktopAccess<'_>| {
            events.push(panel.widgets.as_mut().unwrap().desktop_event(
                &mut panel.model.scene,
                None,
                &mut access,
                false,
            ));
        };
        dispatch(&mut panel, access(Some(&mut sink)));
        assert_eq!(text(&panel, field), "保留");
        if move_selection {
            panel
                .widgets
                .as_mut()
                .unwrap()
                .widgets
                .edit_text(
                    &mut panel.model.scene,
                    field,
                    Edit::Select(Selection {
                        anchor: 0,
                        caret: 0,
                    }),
                )
                .unwrap();
        }
        let revision = panel
            .widgets
            .as_ref()
            .unwrap()
            .widgets
            .text_editor(field)
            .unwrap()
            .revision();
        sink.0.take().unwrap().resolve(accept);
        if supersede {
            panel.widgets.as_mut().unwrap().ime.clipboard = Some((field, ClipboardAction::Paste));
        }
        dispatch(&mut panel, access(None));
        assert_eq!(
            text(&panel, field),
            "保留",
            "ACK must wait until the end of the ordinary host batch"
        );
        panel
            .widgets
            .as_mut()
            .unwrap()
            .finish_clipboard_cut(&mut panel.model.scene);
        dispatch(&mut panel, access(None));
        let state = panel.widgets.as_mut().unwrap();
        if accept && !move_selection && !supersede {
            assert!(
                matches!(events.as_slice(), [None, None, Some(DesktopEvent::Widget(WidgetMessage::TextChanged { node, .. }))] if *node == field)
            );
            assert_eq!(state.widgets.text_editor(field).unwrap().text(), "");
            state
                .widgets
                .edit_text(&mut panel.model.scene, field, Edit::Undo)
                .unwrap();
        } else {
            assert!(events.iter().all(Option::is_none));
            assert_eq!(
                state.widgets.text_editor(field).unwrap().revision(),
                revision
            );
        }
        assert_eq!(text(&panel, field), "保留");
    }
}

#[cfg(feature = "desktop-services")]
#[test]
fn ordinary_clipboard_denial_and_empty_paste_preserve_the_document_and_history() {
    use crate::{
        desktop::{Capabilities, DesktopAccess, DesktopError, DesktopEvent},
        text::TextClipboard,
    };
    struct Memory {
        reads: usize,
        writes: usize,
        value: Result<Option<String>, DesktopError>,
    }
    impl TextClipboard for Memory {
        type Error = DesktopError;
        fn read_text(&mut self) -> Result<Option<String>, Self::Error> {
            self.reads += 1;
            std::mem::replace(&mut self.value, Ok(None))
        }
        fn write_text(&mut self, _: &str) -> Result<(), Self::Error> {
            self.writes += 1;
            Err(DesktopError::ClipboardTransfer)
        }
    }
    let (mut panel, field, _) = fixture();
    panel
        .apply_input(Input::WindowFocused { focused: true })
        .unwrap();
    panel.model.scene.set_focus(Some(field)).unwrap();
    let widgets = &mut panel.widgets.as_mut().unwrap().widgets;
    widgets
        .edit_text(&mut panel.model.scene, field, Edit::ReplaceAll("保留"))
        .unwrap();
    widgets
        .edit_text(
            &mut panel.model.scene,
            field,
            Edit::Select(Selection {
                anchor: 0,
                caret: "保留".len(),
            }),
        )
        .unwrap();
    let revision = |panel: &Panel| {
        panel
            .widgets
            .as_ref()
            .unwrap()
            .widgets
            .text_editor(field)
            .unwrap()
            .revision()
    };
    let before = revision(&panel);
    let mut backend = Memory {
        reads: 0,
        writes: 0,
        value: Err(DesktopError::ClipboardTransfer),
    };
    for letter in ['x', 'v', 'v'] {
        let shortcut = Shortcut::new(letter, false).unwrap();
        assert!(
            panel
                .keyboard_input(
                    NativeKey::Character(letter.to_string().into()),
                    None,
                    ElementState::Pressed,
                    false,
                    Some(shortcut),
                    true
                )
                .is_none()
        );
        let mut access = DesktopAccess {
            capabilities: Capabilities {
                text_clipboard: true,
                file_drop: false,
                file_dialog_options: false,
            },
            clipboard: Some(&mut backend),
            dialog: None,
            new_window: None,
            screen_color: Default::default(),
            can_request: true,
        };
        let mut callback =
            |_: DesktopEvent, _: &mut Scene, _: &mut Widgets, _: &mut DesktopAccess<'_>| {
                panic!("failed clipboard request must not emit a callback")
            };
        assert!(
            !panel
                .dispatch_desktop(&mut callback, &mut access, None)
                .unwrap()
        );
        assert_eq!(revision(&panel), before);
        assert_eq!(text(&panel, field), "保留");
    }
    assert_eq!((backend.reads, backend.writes), (2, 1));
    panel
        .widgets
        .as_mut()
        .unwrap()
        .widgets
        .edit_text(&mut panel.model.scene, field, Edit::Undo)
        .unwrap();
    assert_eq!(text(&panel, field), "A");
}

#[test]
fn basic_window_callbacks_cancel_old_mark_and_drop_while_draining() {
    let (mut panel, a, b) = fixture();
    panel
        .apply_input(Input::WindowFocused { focused: true })
        .unwrap();
    panel.model.scene.set_focus(Some(a)).unwrap();
    panel.editor_ime(Ime::Enabled);
    panel.editor_ime(Ime::Preedit("中文".into(), Some((3, 6))));
    assert_eq!(text(&panel, a), "A");
    let state = panel.widgets.as_mut().unwrap();
    assert!(state.widgets.text_field(a).unwrap().composing());
    panel.model.scene.set_focus(Some(b)).unwrap();
    panel.sync_text_focus();
    assert!(panel.widgets.as_ref().unwrap().ime.draining);
    panel.editor_ime(Ime::Preedit("迟".into(), None));
    panel.editor_ime(Ime::Commit("迟".into()));
    panel.editor_ime(Ime::Disabled);
    panel.editor_ime(Ime::Commit("迟".into())); // B has not received Enabled.
    assert_eq!(text(&panel, a), "A");
    assert_eq!(text(&panel, b), "B");
    assert!(panel.widgets.as_ref().unwrap().pending.is_none());
    panel.editor_ime(Ime::Enabled);
    panel.editor_ime(Ime::Commit("中文".into())); // Commit without visible preedit.
    assert_eq!(text(&panel, b), "B中文");
    let state = panel.widgets.as_mut().unwrap();
    assert!(matches!(state.pending, Some(WidgetMessage::TextChanged { node, .. }) if node == b));
    state
        .widgets
        .edit_text(&mut panel.model.scene, b, Edit::Undo)
        .unwrap();
    assert_eq!(text(&panel, b), "B");
}

#[cfg(feature = "accessibility")]
#[test]
fn ordinary_ax_focus_round_trip_drains_the_old_ime_before_redraw() {
    use accesskit::{Action, ActionRequest, NodeId as AxId, TreeId};
    let (mut panel, a, b) = fixture();
    panel
        .apply_input(Input::WindowFocused { focused: true })
        .unwrap();
    let focus = |panel: &mut Panel, node: NodeId| {
        panel.apply_ax_action(
            ActionRequest {
                action: Action::Focus,
                target_node: AxId(node.a11y_number()),
                target_tree: TreeId::ROOT,
                data: None,
            },
            1.,
        )
    };
    focus(&mut panel, a);
    panel.editor_ime(Ime::Enabled);
    panel.editor_ime(Ime::Preedit("旧候选".into(), None));
    let composing = |panel: &Panel| {
        panel
            .widgets
            .as_ref()
            .unwrap()
            .widgets
            .text_field(a)
            .unwrap()
            .composing()
    };
    assert!(composing(&panel));
    focus(&mut panel, b);
    assert!(!composing(&panel));
    focus(&mut panel, a);
    panel.editor_ime(Ime::Commit("迟到".into()));
    assert_eq!(text(&panel, a), "A");
    panel.editor_ime(Ime::Disabled);
    panel.editor_ime(Ime::Enabled);
    panel.editor_ime(Ime::Commit("新".into()));
    assert_eq!(text(&panel, a), "A新");
}

#[test]
fn clear_preedit_does_not_edit_the_document_or_undo_history() {
    let (mut panel, a, _) = fixture();
    panel
        .apply_input(Input::WindowFocused { focused: true })
        .unwrap();
    panel.model.scene.set_focus(Some(a)).unwrap();
    panel.editor_ime(Ime::Enabled);
    panel.editor_ime(Ime::Preedit("测试".into(), Some((1, 3))));
    panel.editor_ime(Ime::Preedit(String::new(), None));
    let state = panel.widgets.as_mut().unwrap();
    assert!(!state.widgets.text_field(a).unwrap().composing());
    assert!(
        !state
            .widgets
            .edit_text(&mut panel.model.scene, a, Edit::Undo)
            .unwrap()
    );
    assert!(state.pending.is_none());
    assert_eq!(text(&panel, a), "A");
}

#[test]
fn ordinary_keyboard_routes_save_with_idle_text_focus_but_never_during_a_mark() {
    use crate::controls::{ButtonStyle, ControlChange, ControlId, ControlKind, ControlSpec};

    let (mut panel, field, _) = fixture();
    let scene = &mut panel.model.scene;
    let button = scene
        .insert(NodeSpec {
            parent: None,
            bounds: scene.widget_viewport(),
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
    let id = ControlId(77);
    let widgets = &mut panel.widgets.as_mut().unwrap().widgets;
    widgets
        .bind(
            scene,
            button,
            Widget::Control {
                id,
                label: "Save".into(),
                skin: None,
                spec: ControlSpec {
                    kind: ControlKind::Button(ButtonStyle::Primary),
                    enabled: true,
                },
            },
        )
        .unwrap();
    let save = Shortcut::new('s', false).unwrap();
    widgets.bind_shortcut(id, save).unwrap();
    widgets.bind_text_submit(scene, field, Some(id)).unwrap();
    panel
        .apply_input(Input::WindowFocused { focused: true })
        .unwrap();
    let press = |panel: &mut Panel, state, repeat| {
        if let Some(input) = panel.keyboard_input(
            NativeKey::Character("s".into()),
            None,
            state,
            repeat,
            Some(save),
            true,
        ) {
            panel.apply_input(input).unwrap();
        }
        panel.widgets.as_mut().unwrap().pending.take()
    };
    for focus in [button, field] {
        panel.model.scene.set_focus(Some(focus)).unwrap();
        assert!(
            matches!(press(&mut panel, ElementState::Pressed, false),
            Some(WidgetMessage::Control(event)) if event.control == id && event.change == ControlChange::Activated),
            "focus {focus:?}"
        );
        assert!(press(&mut panel, ElementState::Pressed, true).is_none());
        assert!(press(&mut panel, ElementState::Released, false).is_none());
    }
    let enter = |panel: &mut Panel, state, repeat| {
        if let Some(input) = panel.keyboard_input(
            NativeKey::Named(NamedKey::Enter),
            None,
            state,
            repeat,
            None,
            true,
        ) {
            panel.apply_input(input).unwrap();
        }
        panel.widgets.as_mut().unwrap().pending.take()
    };
    assert!(
        matches!(enter(&mut panel, ElementState::Pressed, false), Some(WidgetMessage::Control(event)) if event.control == id && event.change == ControlChange::Activated)
    );
    assert!(enter(&mut panel, ElementState::Pressed, true).is_none());
    assert!(enter(&mut panel, ElementState::Released, false).is_none());
    panel.widgets.as_mut().unwrap().ime.focus(Some(field));
    panel.editor_ime(Ime::Enabled);
    panel.editor_ime(Ime::Preedit("候選".into(), None));
    assert!(
        panel
            .widgets
            .as_ref()
            .unwrap()
            .widgets
            .text_field(field)
            .unwrap()
            .composing()
    );
    #[cfg(feature = "accessibility")]
    {
        use accesskit::{Action, NodeId as AxId};
        let scene = &mut panel.model.scene;
        let widgets = &mut panel.widgets.as_mut().unwrap().widgets;
        let advertises = |widgets: &mut Widgets, scene: &mut Scene| {
            let viewport = scene.widget_viewport();
            let target = widgets
                .ax_project(scene, "Draft", viewport, 1.)
                .nodes
                .into_iter()
                .find(|(node, _)| *node == AxId(button.a11y_number()))
                .unwrap()
                .1;
            (
                target.supports_action(Action::Click),
                target.supports_action(Action::Focus),
            )
        };
        // The submit binding itself guards this button. Remove it to test
        // installing and clearing an explicit guard on the same transaction.
        scene.take_damage();
        widgets.bind_text_submit(scene, field, None).unwrap();
        assert!(scene.take_damage().is_some());
        assert_eq!(advertises(widgets, scene), (true, true));
        widgets.set_text_action_guards(scene, field, &[id]).unwrap();
        assert!(scene.take_damage().is_some());
        assert_eq!(advertises(widgets, scene), (false, false));
        widgets.set_text_action_guards(scene, field, &[id]).unwrap();
        assert!(scene.take_damage().is_none());
        widgets.set_text_action_guards(scene, field, &[]).unwrap();
        assert!(scene.take_damage().is_some());
        assert_eq!(advertises(widgets, scene), (true, true));
        widgets.bind_text_submit(scene, field, Some(id)).unwrap();
        assert!(scene.take_damage().is_some());
        assert_eq!(advertises(widgets, scene), (false, false));
    }
    assert!(press(&mut panel, ElementState::Pressed, false).is_none());
    assert!(enter(&mut panel, ElementState::Pressed, false).is_none());
    assert_eq!(text(&panel, field), "A");
    panel.editor_ime(Ime::Preedit(String::new(), None));
    assert!(press(&mut panel, ElementState::Pressed, false).is_some());
    assert!(enter(&mut panel, ElementState::Pressed, false).is_some());
    panel.editor_ime(Ime::Commit("新".into()));
    assert!(
        matches!(panel.widgets.as_mut().unwrap().pending.take(), Some(WidgetMessage::TextChanged { node, .. }) if node == field)
    );
    let undo = Shortcut::new('z', false).unwrap();
    assert!(
        panel
            .keyboard_input(
                NativeKey::Character("z".into()),
                None,
                ElementState::Pressed,
                false,
                Some(undo),
                true
            )
            .is_none()
    );
}

#[cfg(feature = "desktop-services")]
#[test]
fn clipboard_key_reservation_follows_the_runner_not_the_cargo_feature() {
    let (mut panel, field, _) = fixture();
    panel
        .apply_input(Input::WindowFocused { focused: true })
        .unwrap();
    panel.model.scene.set_focus(Some(field)).unwrap();
    let paste = Shortcut::new('v', false).unwrap();
    let key = |panel: &mut Panel, services| {
        panel.keyboard_input(
            NativeKey::Character("v".into()),
            None,
            ElementState::Pressed,
            false,
            Some(paste),
            services,
        )
    };
    assert_eq!(
        key(&mut panel, false),
        Some(Input::Key {
            key: Key::Command(paste),
            phase: Phase::Pressed
        })
    );
    assert!(panel.widgets.as_ref().unwrap().ime.clipboard.is_none());
    assert_eq!(key(&mut panel, true), None);
    assert_eq!(
        panel.widgets.as_ref().unwrap().ime.clipboard,
        Some((field, crate::text::ClipboardAction::Paste))
    );
    assert_eq!(text(&panel, field), "A");
}

#[test]
fn selection_and_same_text_replacement_invalidate_context_without_text_changed() {
    let (mut panel, node, _) = fixture();
    let state = panel.widgets.as_mut().unwrap();
    let scene = &mut panel.model.scene;
    let before = state.widgets.text_editor(node).unwrap().revision();
    assert!(state.editor_command(scene, node, Shortcut::new('a', false).unwrap(), false));
    let selected = state.widgets.text_editor(node).unwrap();
    assert_ne!(selected.revision(), before);
    assert_eq!(
        selected.selection(),
        Selection {
            anchor: 0,
            caret: 1
        }
    );
    assert!(state.pending.is_none(), "select-all emitted TextChanged");

    let before = selected.revision();
    state.commit_text(scene, node, "A");
    let collapsed = state.widgets.text_editor(node).unwrap();
    assert_ne!(collapsed.revision(), before);
    assert_eq!(
        collapsed.selection(),
        Selection {
            anchor: 1,
            caret: 1
        }
    );
    assert!(
        state.pending.is_none(),
        "same-text IME commit emitted TextChanged"
    );

    state.commit_text(scene, node, "中");
    let editor = state.widgets.text_editor(node).unwrap();
    assert_eq!(editor.text(), "A中");
    assert!(
        matches!(state.pending.take(), Some(WidgetMessage::TextChanged { node: actual, revision }) if actual == node && revision == editor.revision())
    );
    assert!(state.editor_command(scene, node, Shortcut::new('z', false).unwrap(), false));
    assert!(
        matches!(state.pending.take(), Some(WidgetMessage::TextChanged { node: actual, .. }) if actual == node)
    );
    assert_eq!(state.widgets.text_editor(node).unwrap().text(), "A");
}

#[test]
fn candidate_geometry_follows_focus_move_resize_and_scale_without_committing() {
    let (mut panel, a, b) = fixture();
    let a_bounds = RectPx {
        left: 4,
        top: 1,
        right: 145,
        bottom: 35,
    };
    let b_bounds = RectPx {
        left: 10,
        top: 38,
        right: 98,
        bottom: 76,
    };
    panel.model.scene.set_bounds(a, a_bounds).unwrap();
    panel.model.scene.set_bounds(b, b_bounds).unwrap();
    panel
        .apply_input(Input::WindowFocused { focused: true })
        .unwrap();
    panel.model.scene.set_focus(Some(a)).unwrap();
    panel.editor_ime(Ime::Enabled);
    panel.editor_ime(Ime::Preedit("汉字👩‍💻".into(), None));
    let state = panel.widgets.as_mut().unwrap();
    let first = state.candidate_anchor(&panel.model.scene, 1.).unwrap();
    assert_eq!(first.intersect(a_bounds), Some(first));
    panel.model.scene.set_focus(Some(b)).unwrap();
    panel.sync_text_focus();
    assert!(
        panel
            .widgets
            .as_mut()
            .unwrap()
            .candidate_anchor(&panel.model.scene, 1.)
            .is_none()
    );
    panel.editor_ime(Ime::Disabled);
    panel.editor_ime(Ime::Enabled);
    // Preedit extends past the viewport and must scroll the caret into B.
    panel.editor_ime(Ime::Preedit(
        "候选文本很长，可以滚动并保持焦点".into(),
        None,
    ));
    let state = panel.widgets.as_mut().unwrap();
    let original = state.candidate_anchor(&panel.model.scene, 1.).unwrap();
    assert_eq!(original.intersect(b_bounds), Some(original));
    assert!(original.left > first.left || original.top > first.top);
    let resized = RectPx {
        left: 25,
        top: 24,
        right: 80,
        bottom: 71,
    };
    panel.model.scene.set_bounds(b, resized).unwrap();
    for scale in [1.25, 2.] {
        let anchor = state.candidate_anchor(&panel.model.scene, scale).unwrap();
        assert_eq!(anchor.intersect(resized), Some(anchor));
        assert_ne!(anchor, original);
    }
    assert_eq!(text(&panel, a), "A");
    assert_eq!(text(&panel, b), "B");
    panel.editor_ime(Ime::Preedit(String::new(), None));
    assert_eq!(text(&panel, b), "B");
    panel.editor_ime(Ime::Commit("汉字".into()));
    assert_eq!(text(&panel, b), "B汉字");
    panel
        .widgets
        .as_mut()
        .unwrap()
        .widgets
        .edit_text(&mut panel.model.scene, b, Edit::Undo)
        .unwrap();
    assert_eq!(text(&panel, b), "B");
}
