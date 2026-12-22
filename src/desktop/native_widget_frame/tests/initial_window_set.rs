use super::*;
use crate::text::TextClipboard;
use std::{cell::RefCell, path::Path, rc::Rc};

fn window(title: &str, width: u32) -> WidgetWindow {
    let view = SceneWindow {
        options: WindowOptions {
            title: title.into(),
            width,
            height: 40,
        },
        scene: Scene::new(RectPx {
            left: 0,
            top: 0,
            right: 80,
            bottom: 40,
        })
        .unwrap(),
        layout: None,
        background: Theme::default().workspace,
    };
    WidgetWindow {
        view,
        widgets: Widgets::new(Theme::default()).unwrap(),
    }
}

#[test]
fn empty_and_late_invalid_initial_windows_fail_preflight() {
    assert!(matches!(
        NativeDesktopHost::initial_windows(Vec::new(), Box::new(|_, _, _, _| Ok(()))),
        Err(SceneAppError::NoWindows),
    ));
    assert!(matches!(
        NativeDesktopHost::initial_windows(
            vec![window("first", 80), window("second", 0)],
            Box::new(|_, _, _, _| Ok(())),
        ),
        Err(SceneAppError::WindowSizeZero { index: 1 }),
    ));
}

#[test]
fn initial_widget_validation_has_the_same_precedence_as_the_ordinary_runner() {
    let mut bad = window("invalid binding", 80);
    let rect = RectPx {
        left: 0,
        top: 0,
        right: 30,
        bottom: 20,
    };
    let node = bad
        .view
        .scene
        .insert(NodeSpec {
            parent: None,
            bounds: rect,
            fill: Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            },
            visible: true,
            focusable: false,
            hit_testable: false,
        })
        .unwrap();
    bad.widgets
        .bind(
            &bad.view.scene,
            node,
            Widget::Label {
                text: "test".into(),
            },
        )
        .unwrap();
    bad.view.scene.remove(node).unwrap();
    assert!(matches!(
        NativeDesktopHost::initial_windows(
            vec![window("invalid size", 0), bad],
            Box::new(|_, _, _, _| Ok(())),
        ),
        Err(SceneAppError::Widget(WidgetError::UnknownNode { node: actual })) if actual == node,
    ));
}

struct Clipboard;
impl TextClipboard for Clipboard {
    type Error = DesktopError;

    fn read_text(&mut self) -> Result<Option<String>, DesktopError> {
        Ok(None)
    }

    fn write_text(&mut self, _: &str) -> Result<(), DesktopError> {
        Ok(())
    }
}

#[test]
fn initial_windows_share_one_callback_while_opened_children_remain_scoped() {
    let events = Rc::new(RefCell::new(Vec::new()));
    let root_events = events.clone();
    let (mut host, mut frames) = NativeDesktopHost::initial_windows(
        vec![window("first", 80), window("second", 80)],
        Box::new(move |event, _, _, access| {
            let mut events = root_events.borrow_mut();
            match event {
                DesktopEvent::File(FileEvent::Dropped(path)) if path == Path::new("/first") => {
                    assert!(events.is_empty());
                    events.push("first");
                }
                DesktopEvent::File(FileEvent::Dropped(path)) if path == Path::new("/second") => {
                    assert_eq!(*events, ["first"]);
                    events.push("second");
                    access.request_file(
                        DialogId(4),
                        FileDialog::Open {
                            title: "Select".into(),
                        },
                    )?;
                }
                DesktopEvent::DialogComplete {
                    id: DialogId(4),
                    choice: FileChoice::NoSelection,
                } => {
                    assert_eq!(*events, ["first", "second"]);
                    events.push("cancel");
                    let child_events = root_events.clone();
                    access.open_window(window("child", 80), move |event, _, _, _| {
                        assert_eq!(
                            event,
                            DesktopEvent::File(FileEvent::Dropped("/child".into()))
                        );
                        child_events.borrow_mut().push("child");
                        Ok(())
                    })?;
                }
                _ => panic!("unexpected event in the shared handler: {event:?}"),
            }
            Ok(())
        }),
    )
    .unwrap();
    assert_eq!(frames.len(), 2);
    let mut first = frames.next().unwrap();
    let mut second = frames.next().unwrap();
    assert!(frames.next().is_none());
    assert_eq!(first.options().title, "first");
    assert_eq!(second.options().title, "second");
    let mut clipboard = Clipboard;
    let dropped = |path: &str| Some(FileEvent::Dropped(path.into()));
    #[cfg(target_os = "macos")]
    {
        let first_event = host
            .dispatch_pending(&mut first, dropped("/first"), &mut clipboard)
            .unwrap();
        assert!(first_event.window.is_none() && first_event.dialog.is_none());
        drop(first);
        let second_event = host
            .dispatch_pending(&mut second, dropped("/second"), &mut clipboard)
            .unwrap();
        assert!(second_event.window.is_none());
        let (sheet, _) = second_event.dialog.unwrap();
        let mut child = host
            .complete_dialog(&mut second, sheet, FileChoice::NoSelection, &mut clipboard)
            .unwrap()
            .unwrap();
        drop(second);
        let child_event = host
            .dispatch_pending(&mut child, dropped("/child"), &mut clipboard)
            .unwrap();
        assert!(child_event.window.is_none() && child_event.dialog.is_none());
    }
    #[cfg(target_os = "linux")]
    {
        assert!(
            host.dispatch_with_clipboard(
                &mut first,
                dropped("/first"),
                &mut clipboard,
                |_| unreachable!()
            )
            .unwrap()
            .is_none()
        );
        drop(first);
        let mut child = host
            .dispatch_with_clipboard(&mut second, dropped("/second"), &mut clipboard, |request| {
                assert!(matches!(request, FileDialog::Open { title } if title == "Select"));
                (FileChoice::NoSelection, true)
            })
            .unwrap()
            .unwrap();
        drop(second);
        assert!(
            host.dispatch_with_chooser(&mut child, dropped("/child"), None, |_| unreachable!())
                .unwrap()
                .is_none()
        );
    }
    assert_eq!(*events.borrow(), ["first", "second", "cancel", "child"]);
}
