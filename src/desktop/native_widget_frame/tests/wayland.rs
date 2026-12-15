use super::*;

#[cfg(target_os = "linux")]
#[test]
fn private_text_focus_never_assigns_the_native_ime_but_accepts_local_keys() {
    let (mut frame, [ordinary, password]) = fixture_with_password(true);
    assert!(!frame.private_text_focus());
    tab(&mut frame);
    assert_eq!(frame.text_node(), Some(ordinary));
    assert!(!frame.private_text_focus());
    tab(&mut frame);
    assert!(frame.private_text_focus());
    assert_eq!(frame.text_node(), None);
    assert!(!frame.commit("native IME is not the owner"));
    assert!(frame.type_character('界'));
    assert_eq!(
        frame.widgets.widgets.text_editor(password).unwrap().text(),
        "private界"
    );
    assert!(frame.local_text_navigation(Key::Backspace, false, false));
    assert_eq!(
        frame.widgets.widgets.text_editor(password).unwrap().text(),
        "private"
    );
    let command = |letter, shift| crate::input::Shortcut::new(letter, shift).unwrap();
    assert!(frame.local_text_command(command('a', false)));
    assert!(frame.local_text_navigation(Key::Backspace, false, true));
    assert!(
        frame
            .widgets
            .widgets
            .text_editor(password)
            .unwrap()
            .text()
            .is_empty()
    );
    // Passwords deliberately keep no undo history.
    assert!(frame.local_text_command(command('z', false)));
    assert!(frame.local_text_command(command('z', true)));
    assert!(
        frame
            .widgets
            .widgets
            .text_editor(password)
            .unwrap()
            .text()
            .is_empty()
    );
    frame
        .input(Input::WindowFocused { focused: false }, false)
        .unwrap();
    assert!(!frame.private_text_focus());
    assert!(!frame.type_character('x'));
    assert!(!frame.local_text_command(command('z', false)));
}

#[cfg(target_os = "linux")]
#[test]
fn ordinary_local_editor_keeps_undo_and_redo() {
    let (mut frame, _) = fixture();
    tab(&mut frame);
    assert!(frame.commit("前é"));
    let undo = |shift| crate::input::Shortcut::new('z', shift).unwrap();
    assert!(frame.local_text_command(undo(false)));
    assert_eq!(frame.editor().unwrap().text(), "");
    assert!(frame.local_text_command(undo(true)));
    assert_eq!(frame.editor().unwrap().text(), "前é");
}

#[cfg(all(target_os = "linux", feature = "desktop-services"))]
#[test]
fn password_shortcuts_allow_paste_without_exporting_selected_text() {
    use crate::text::TextClipboard;
    struct Clipboard;
    impl TextClipboard for Clipboard {
        type Error = DesktopError;
        fn read_text(&mut self) -> Result<Option<String>, DesktopError> {
            Ok(Some("é前".into()))
        }
        fn write_text(&mut self, _: &str) -> Result<(), DesktopError> {
            panic!("private clipboard export reached the service")
        }
    }
    let (mut frame, [_, password]) = fixture_with_password(true);
    frame.handler = Some(Box::new(|_, _, _, _| Ok(())));
    let mut host = NativeDesktopHost::default();
    tab(&mut frame);
    tab(&mut frame);
    assert!(frame.local_text_command(crate::input::Shortcut::new('a', false).unwrap()));
    for (letter, expected) in [('c', "private"), ('x', "private"), ('v', "é前")] {
        assert!(frame.local_text_command(crate::input::Shortcut::new(letter, false).unwrap()));
        assert!(
            host.dispatch_x11(&mut frame, None, &mut Clipboard, |_| unreachable!())
                .unwrap()
                .is_none()
        );
        assert_eq!(
            frame.widgets.widgets.text_editor(password).unwrap().text(),
            expected
        );
        assert_eq!(frame.text_node(), None);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn wayland_surrounding_uses_the_retained_document_and_one_versioned_undo() {
    use crate::text::{ByteRange, Selection, TextError, VersionedRange};
    let (mut frame, [first, second]) = fixture_with_password(true);
    tab(&mut frame);
    assert!(frame.commit("Aé前"));
    let surrounding = frame.ime_surrounding(5).unwrap();
    assert_eq!((surrounding.base, surrounding.text), (1, "é前"));
    let prior = VersionedRange {
        revision: surrounding.revision,
        range: ByteRange { start: 3, end: 6 },
    };
    // Querying surrounding content must not open a composition and block input.
    assert!(frame.local_text_navigation(Key::Left, true, false));
    assert_eq!(
        frame.editor().unwrap().selection(),
        Selection {
            anchor: 6,
            caret: 3
        }
    );
    assert!(matches!(
        frame.commit_surrounding(first, "界", prior),
        Err(TextError::StaleRevision)
    ));
    assert_eq!(frame.editor().unwrap().text(), "Aé前");
    let live = VersionedRange {
        revision: frame.ime_surrounding(5).unwrap().revision,
        ..prior
    };
    frame.preedit("ni", Some((2, 2)));
    assert_eq!(frame.ime_surrounding(5).unwrap().text, "é前");
    let split = VersionedRange {
        range: ByteRange { start: 2, end: 6 },
        ..live
    };
    assert!(matches!(
        frame.commit_surrounding(first, "界", split),
        Err(TextError::InvalidByteRange { .. })
    ));
    assert_eq!(frame.editor().unwrap().display().marked, "ni");
    assert_eq!(frame.editor().unwrap().text(), "Aé前");
    assert!(frame.commit_surrounding(first, "界", live).unwrap());
    assert_eq!(frame.editor().unwrap().text(), "Aé界");
    assert!(frame.editor().unwrap().display().marked.is_empty());
    assert!(frame.edit(Edit::Undo).unwrap());
    assert_eq!(frame.editor().unwrap().text(), "Aé前");
    tab(&mut frame);
    assert!(frame.ime_surrounding(4000).is_none());
    assert!(matches!(
        frame.commit_surrounding(second, "x", live),
        Err(TextError::StaleSession)
    ));
    assert_eq!(
        frame.widgets.widgets.text_editor(second).unwrap().text(),
        "private"
    );
    assert!(frame.local_text_navigation(Key::Backspace, false, false));
    assert!(frame.ime_surrounding(4000).is_none());
    assert_eq!(
        frame.widgets.widgets.text_editor(second).unwrap().text(),
        "privat"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn wayland_line_edges_keep_selection_direction_and_preserve_preedit() {
    use crate::text::Selection;
    let (mut frame, _) = fixture_with_password(false);
    tab(&mut frame);
    assert!(frame.commit("Aé前"));
    frame.local_text_line_edge(false, true);
    assert_eq!(
        frame.editor().unwrap().selection(),
        Selection {
            anchor: 6,
            caret: 0
        }
    );
    frame.local_text_line_edge(true, false);
    let end = Selection {
        anchor: 6,
        caret: 6,
    };
    assert_eq!(frame.editor().unwrap().selection(), end);
    frame.preedit("ni", Some((2, 2)));
    frame.local_text_line_edge(false, false);
    let editor = frame.editor().unwrap();
    assert_eq!(editor.selection(), end);
    assert_eq!(editor.display().marked, "ni");
}

#[cfg(all(target_os = "linux", feature = "desktop-services"))]
#[test]
fn linux_scoped_chooser_is_one_shot_and_preserves_its_frame_and_capabilities() {
    use crate::text::TextClipboard;
    use std::{cell::Cell, path::PathBuf, rc::Rc};

    struct Clip;
    impl TextClipboard for Clip {
        type Error = DesktopError;
        fn read_text(&mut self) -> Result<Option<String>, DesktopError> {
            Ok(None)
        }
        fn write_text(&mut self, _: &str) -> Result<(), DesktopError> {
            Ok(())
        }
    }

    for (x11, with_clipboard, restores_focus) in [
        (true, true, true),
        (false, true, true),
        (false, false, false),
    ] {
        let (mut frame, _) = fixture();
        let mut host = NativeDesktopHost::default();
        let calls = Rc::new(Cell::new(0));
        let seen = calls.clone();
        let id = DialogId(9);
        let dialog = || FileDialog::Open {
            title: "Choose 東京".into(),
        };
        let selected = PathBuf::from("/tmp/前橋😀.txt");
        let expected = selected.clone();
        frame.handler = Some(Box::new(move |event, _, _, access| {
            assert_eq!(access.capabilities().text_clipboard, with_clipboard);
            assert_eq!(access.capabilities().file_drop, with_clipboard);
            match event {
                DesktopEvent::File(FileEvent::Dropped(path)) => {
                    assert_eq!(path, PathBuf::from("/tmp/서울.txt"));
                    assert_eq!(seen.replace(1), 0);
                    access.request_file(id, dialog())?;
                }
                DesktopEvent::DialogComplete { id: actual, choice } => {
                    assert_eq!(actual, id);
                    assert_eq!(choice, FileChoice::Selected(expected.clone()));
                    assert_eq!(seen.replace(2), 1);
                    assert!(matches!(
                        access.request_file(id, dialog()),
                        Err(DesktopError::DialogPending)
                    ));
                }
                _ => unreachable!(),
            }
            Ok(())
        }));
        let choose = move |request| {
            assert_eq!(request, dialog());
            (FileChoice::Selected(selected), restores_focus)
        };
        let file = Some(FileEvent::Dropped(PathBuf::from("/tmp/서울.txt")));
        let mut clip = Clip;
        let child = if x11 {
            host.dispatch_x11(&mut frame, file, &mut clip, choose)
        } else {
            let selection =
                with_clipboard.then_some(&mut clip as &mut dyn TextClipboard<Error = DesktopError>);
            host.dispatch_wayland(&mut frame, file, selection, choose)
        };
        assert!(child.unwrap().is_none());
        assert_eq!(calls.get(), 2);
        assert_eq!(frame.input.focused(), restores_focus);
        assert!(frame.handler.is_some());
        assert!(
            host.dispatch_wayland(&mut frame, None, None, |_| panic!(
                "chooser requested again"
            ))
            .unwrap()
            .is_none()
        );
    }
}
