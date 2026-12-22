//! Run the real Quick Notes callback with an offscreen retained AX/IME driver.
#![cfg(target_os = "macos")]

#[path = "../examples/quick_notes.rs"]
mod recipe;

use pixelui::{scene::Scene, widgets::Widgets};
use recipe::build;

// Compile the exact native entry point without calling it from the test.
const _: fn() -> Result<(), Box<dyn std::error::Error>> = recipe::main;

#[test]
fn quick_notes_routes_idle_add_and_both_keys_without_submitting_a_live_mark() {
    use accesskit::{Action, ActionRequest, Role, TreeId};
    use pixelui::widgets::WidgetMessage;
    use pixelui::{
        desktop::{DesktopError, DesktopEvent, NativeDesktopHost},
        input::{Input, Key, Phase, Shortcut},
        raster::ExtentPx,
        scene::FocusDirection,
        text::TextClipboard,
    };
    use std::{cell::RefCell, rc::Rc};
    struct NoClipboard;
    impl TextClipboard for NoClipboard {
        type Error = DesktopError;
        fn read_text(&mut self) -> Result<Option<String>, Self::Error> {
            panic!("unexpected read")
        }
        fn write_text(&mut self, _: &str) -> Result<(), Self::Error> {
            panic!("unexpected write")
        }
    }
    let (window, app) = build().unwrap();
    let (draft, list) = (app.draft, app.list);
    let app = Rc::new(RefCell::new(app));
    let state = app.clone();
    let control_messages = Rc::new(RefCell::new(Vec::new()));
    let controls = control_messages.clone();
    let callback = move |event,
                         scene: &mut Scene,
                         widgets: &mut Widgets,
                         _access: &mut pixelui::desktop::DesktopAccess<'_>| {
        if let DesktopEvent::Widget(message) = event {
            if let WidgetMessage::Control(event) = message {
                controls.borrow_mut().push(event);
            }
            state.borrow_mut().event(message, scene, widgets)?;
        }
        Ok(())
    };
    let (mut host, mut frames) =
        NativeDesktopHost::initial_windows(vec![window], Box::new(callback)).unwrap();
    let mut frame = frames.next().unwrap();
    frame
        .resize(
            ExtentPx {
                width: 400,
                height: 300,
            },
            1.,
        )
        .unwrap();
    frame
        .input(Input::WindowFocused { focused: true }, false)
        .unwrap();
    frame
        .input(
            Input::Key {
                key: Key::Tab(FocusDirection::Forward),
                phase: Phase::Pressed,
            },
            false,
        )
        .unwrap();
    assert_eq!(frame.text_node(), Some(draft));
    assert!(frame.commit("草稿"));
    host.dispatch_pending(&mut frame, None, &mut NoClipboard)
        .unwrap();
    let (add, bounds) = frame
        .accessibility_tree()
        .unwrap()
        .nodes
        .into_iter()
        .find_map(|(id, node)| {
            (node.role() == Role::Button && node.label() == Some("添加笔记"))
                .then(|| (id, node.bounds().unwrap()))
        })
        .unwrap();
    let children = |frame: &mut pixelui::desktop::NativeWidgetFrame| {
        frame
            .accessibility_tree()
            .unwrap()
            .nodes
            .into_iter()
            .find_map(|(_, node)| (node.role() == Role::ListBox).then(|| node.children().len()))
            .unwrap()
    };
    let click = || ActionRequest {
        action: Action::Click,
        target_node: add,
        target_tree: TreeId::ROOT,
        data: None,
    };
    let pointer_click = |frame: &mut pixelui::desktop::NativeWidgetFrame| {
        use pixelui::{input::PointerButton, scene::PointPx};
        let position = PointPx {
            x: ((bounds.x0 + bounds.x1) / 2.) as i32,
            y: ((bounds.y0 + bounds.y1) / 2.) as i32,
        };
        frame
            .input(Input::PointerMoved { position }, false)
            .unwrap();
        for phase in [Phase::Pressed, Phase::Released] {
            frame
                .input(
                    Input::PointerButton {
                        button: PointerButton::Primary,
                        phase,
                    },
                    false,
                )
                .unwrap();
        }
    };
    for mark in ["候選", ""] {
        if mark.is_empty() {
            assert!(frame.begin_preedit());
        } else {
            frame.preedit(mark, None);
        }
        assert!(frame.editor().unwrap().is_composing());
        frame.accessibility_action(click());
        host.dispatch_pending(&mut frame, None, &mut NoClipboard)
            .unwrap();
        pointer_click(&mut frame);
        host.dispatch_pending(&mut frame, None, &mut NoClipboard)
            .unwrap();
        assert_eq!(frame.text_node(), Some(draft));
        assert_eq!(frame.editor().unwrap().text(), "草稿");
        assert!(frame.editor().unwrap().is_composing());
        assert_eq!(frame.editor().unwrap().display().marked, mark);
        assert!(app.borrow().notes.is_empty());
        assert_eq!(children(&mut frame), 0);
        assert!(frame.cancel_preedit());
    }
    pointer_click(&mut frame);
    host.dispatch_pending(&mut frame, None, &mut NoClipboard)
        .unwrap();
    assert_eq!(frame.editor().unwrap().text(), "");
    assert_eq!(app.borrow().list, list);
    assert_eq!(app.borrow().notes[0].label, "草稿");
    assert_eq!(children(&mut frame), 1);

    let pointer_add = control_messages.borrow()[0];
    assert_eq!(control_messages.borrow().as_slice(), [pointer_add]);
    for (index, (key, text)) in [
        (Key::Enter, "回车笔记"),
        (
            Key::Command(Shortcut::new('s', false).unwrap()),
            "快捷键笔记",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        assert!(frame.commit(text));
        host.dispatch_pending(&mut frame, None, &mut NoClipboard)
            .unwrap();
        let press = |host: &mut NativeDesktopHost,
                     frame: &mut pixelui::desktop::NativeWidgetFrame| {
            for phase in [Phase::Pressed, Phase::Released] {
                frame.input(Input::Key { key, phase }, false).unwrap();
                host.dispatch_pending(frame, None, &mut NoClipboard)
                    .unwrap();
            }
        };
        for mark in ["候選", ""] {
            if mark.is_empty() {
                assert!(frame.begin_preedit());
            } else {
                frame.preedit(mark, None);
            }
            press(&mut host, &mut frame);
            assert_eq!(frame.text_node(), Some(draft));
            let editor = frame.editor().unwrap();
            assert_eq!(editor.text(), text);
            assert!(editor.is_composing());
            assert_eq!(editor.display().marked, mark);
            assert_eq!(control_messages.borrow().len(), index + 1);
            assert_eq!(app.borrow().notes.len(), index + 1);
            assert_eq!(children(&mut frame), index + 1);
            assert!(frame.cancel_preedit());
        }
        press(&mut host, &mut frame);
        assert_eq!(
            control_messages.borrow().as_slice(),
            vec![pointer_add; index + 2]
        );
        assert_eq!(frame.text_node(), Some(draft));
        assert_eq!(frame.editor().unwrap().text(), "");
        assert_eq!(app.borrow().notes.len(), index + 2);
        assert_eq!(app.borrow().notes[index + 1].label, text);
        assert_eq!(children(&mut frame), index + 2);
        assert!(
            frame
                .accessibility_tree()
                .unwrap()
                .nodes
                .into_iter()
                .any(|(_, node)| node.role() == Role::ListBoxOption && node.label() == Some(text))
        );
    }

    assert!(frame.commit("辅助功能笔记"));
    host.dispatch_pending(&mut frame, None, &mut NoClipboard)
        .unwrap();
    let tree = frame.accessibility_tree().unwrap();
    let field = tree.nodes.iter().find(|(id, _)| *id == tree.focus).unwrap();
    assert_eq!(field.1.role(), Role::TextInput);
    assert_eq!(field.1.label(), Some("新笔记"));
    assert_eq!(field.1.value(), Some("辅助功能笔记"));
    let label = tree
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::Label && n.value() == Some("新笔记"))
        .unwrap()
        .0;
    assert!(
        tree.nodes
            .iter()
            .any(|(id, node)| *id == add && node.supports_action(Action::Click))
    );

    frame.accessibility_action(ActionRequest {
        target_node: label,
        ..click()
    });
    host.dispatch_pending(&mut frame, None, &mut NoClipboard)
        .unwrap();
    assert_eq!(control_messages.borrow().len(), 3);
    assert_eq!(frame.editor().unwrap().text(), "辅助功能笔记");
    assert_eq!(children(&mut frame), 3);

    frame.accessibility_action(click());
    host.dispatch_pending(&mut frame, None, &mut NoClipboard)
        .unwrap();
    host.dispatch_pending(&mut frame, None, &mut NoClipboard)
        .unwrap();
    assert_eq!(control_messages.borrow().as_slice(), [pointer_add; 4]);
    assert_eq!(frame.text_node(), Some(draft));
    assert_eq!(frame.editor().unwrap().text(), "");
    assert_eq!(app.borrow().notes.len(), 4);
    assert_eq!(app.borrow().notes[3].label, "辅助功能笔记");
    assert_eq!(children(&mut frame), 4);
    assert!(
        frame
            .accessibility_tree()
            .unwrap()
            .nodes
            .into_iter()
            .any(|(_, n)| n.role() == Role::ListBoxOption && n.label() == Some("辅助功能笔记"))
    );
}
