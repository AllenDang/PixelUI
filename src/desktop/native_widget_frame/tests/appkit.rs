use super::*;

#[cfg(all(target_os = "macos", feature = "macos-native-shell-experiment"))]
#[test]
fn appkit_replacement_queries_and_undo_share_the_retained_field() {
    use crate::text::Utf16Range;
    let (mut frame, [first, _]) = fixture_with_password(true);
    tab(&mut frame);
    assert!(frame.appkit_insert("前【橋】後😀", None).unwrap());
    let middle = Utf16Range {
        location: 2,
        length: 1,
    };
    assert!(frame.appkit_mark("箸", None, Some(middle)).unwrap());
    assert_eq!(frame.editor().unwrap().text(), "前【橋】後😀");
    assert_eq!(frame.appkit_snapshot().unwrap().text, "前【箸】後😀");
    assert_eq!(frame.appkit_substring(middle).unwrap().0, "箸");
    assert!(
        frame
            .appkit_substring(Utf16Range {
                location: 6,
                length: 1
            })
            .is_none()
    );
    assert!(frame.appkit_insert("箸", Some(middle)).unwrap());
    assert_eq!(frame.editor().unwrap().text(), "前【箸】後😀");
    assert!(frame.edit(Edit::Undo).unwrap());
    assert_eq!(frame.editor().unwrap().text(), "前【橋】後😀");
    frame.appkit_mark("kana", None, Some(middle)).unwrap();
    tab(&mut frame);
    assert_eq!(
        frame
            .widgets
            .widgets
            .text_editor(first)
            .unwrap()
            .display()
            .marked,
        ""
    );
    assert!(frame.appkit_snapshot().is_none());
    assert!(!frame.appkit_insert("late", None).unwrap());
}

#[cfg(all(target_os = "macos", feature = "macos-native-shell-experiment"))]
#[test]
fn appkit_candidate_queries_use_projected_layout_and_hide_passwords() {
    use crate::text::Utf16Range;
    let range = |location, length| Utf16Range { location, length };
    let (mut frame, _) = fixture_with_password(true);
    assert!(frame.appkit_first_rect(Some(range(0, 0))).is_none());
    tab(&mut frame);
    assert!(frame.appkit_insert("A😀Z", None).unwrap());
    assert!(frame.appkit_mark("界", None, Some(range(1, 2))).unwrap());
    let (glyph, _, actual) = frame.appkit_first_rect(Some(range(1, 1))).unwrap();
    assert_eq!(actual, Some(range(1, 1)));
    assert!(glyph.right > glyph.left);
    let (caret, _, actual) = frame.appkit_first_rect(Some(range(0, 0))).unwrap();
    assert_eq!(actual, Some(range(0, 0)));
    assert_eq!(caret.left, caret.right);
    assert!(caret.left < glyph.right);
    assert_eq!(caret.top, glyph.top);
    assert!(
        frame
            .appkit_first_rect(Some(range(1, usize::MAX)))
            .is_none()
    );
    assert!(frame.appkit_cancel());
    assert!(frame.appkit_first_rect(Some(range(2, 1))).is_none());
    assert!(frame.appkit_first_rect(None).is_some());
    tab(&mut frame);
    assert!(frame.appkit_first_rect(Some(range(0, 0))).is_none());
    assert!(frame.appkit_first_rect(None).is_none());
}

#[cfg(all(target_os = "macos", feature = "macos-native-shell-experiment"))]
#[test]
fn appkit_context_opt_out_can_anchor_but_cannot_report_a_document_range() {
    use crate::text::Utf16Range;
    let field = TextField::new(
        TextOptions {
            allow_context: false,
            ..TextOptions::default()
        },
        "foreground".into(),
    )
    .unwrap();
    let (mut frame, _) =
        fixture_with_fields([field, TextField::password(64, "private".into()).unwrap()]);
    tab(&mut frame);
    let (anchor, scale) = frame.candidate_anchor().unwrap();
    assert_eq!(
        frame.appkit_first_rect(Some(Utf16Range {
            location: 0,
            length: 3
        })),
        Some((anchor, scale, None))
    );
}

#[cfg(all(target_os = "macos", feature = "macos-native-shell-experiment"))]
#[test]
fn appkit_ax_replacement_is_one_committed_edit_and_keeps_private_fields_read_only() {
    use accesskit::{Action, ActionData, ActionRequest, NodeId as AxId, TreeId};
    let (mut frame, [first, password]) = fixture_with_password(true);
    tab(&mut frame);
    let request = |target: NodeId, value: &str| ActionRequest {
        action: Action::SetValue,
        target_tree: TreeId::ROOT,
        target_node: AxId(target.a11y_number()),
        data: Some(ActionData::Value(value.into())),
    };
    let first_id = AxId(first.a11y_number());
    let secret_id = AxId(password.a11y_number());
    let tree = frame.accessibility_tree().unwrap();
    let node = &tree.nodes.iter().find(|(id, _)| *id == first_id).unwrap().1;
    assert!(node.supports_action(Action::SetValue));
    assert!(
        node.children().is_empty(),
        "no text range geometry is advertised"
    );
    let secret = &tree
        .nodes
        .iter()
        .find(|(id, _)| *id == secret_id)
        .unwrap()
        .1;
    assert!(!secret.supports_action(Action::SetValue));
    assert_ne!(secret.value(), Some("private"));
    frame.widgets.pending = None;
    frame.accessibility_action(request(password, "must not replace"));
    assert_eq!(
        frame.widgets.widgets.text_editor(password).unwrap().text(),
        "private"
    );
    assert!(frame.widgets.pending.is_none());

    assert!(frame.appkit_mark("未確定😀", None, None).unwrap());
    let tree = frame.accessibility_tree().unwrap();
    let composing = &tree.nodes.iter().find(|(id, _)| *id == first_id).unwrap().1;
    assert!(composing.is_read_only());
    assert!(!composing.supports_action(Action::SetValue));
    assert_eq!(composing.value(), Some(""));
    frame.accessibility_action(request(first, "must not interrupt composition"));
    assert_eq!(frame.editor().unwrap().display().marked, "未確定😀");
    assert!(frame.widgets.pending.is_none());
    assert!(frame.appkit_cancel());

    let oversized = "x".repeat(TextOptions::default().max_document_bytes + 1);
    frame.accessibility_action(request(first, &oversized));
    assert!(frame.editor().unwrap().text().is_empty());
    assert!(frame.widgets.pending.is_none());

    frame.accessibility_action(request(first, "前橋 東京 😀"));
    let editor = frame.editor().unwrap();
    assert_eq!(editor.text(), "前橋 東京 😀");
    let revision = editor.revision();
    assert!(
        matches!(frame.widgets.pending.take(), Some(WidgetMessage::TextChanged { node, revision: observed }) if node == first && observed == revision)
    );
    frame.accessibility_action(request(first, "前橋 東京 😀"));
    assert!(frame.widgets.pending.is_none());
    assert!(frame.edit(Edit::Undo).unwrap());
    assert!(frame.editor().unwrap().text().is_empty());
    assert!(!frame.edit(Edit::Undo).unwrap());
}

#[cfg(all(target_os = "macos", feature = "macos-native-shell-experiment"))]
#[test]
fn appkit_editor_keys_preserve_graphemes_selection_and_active_transactions() {
    use crate::{input::Shortcut, text::Selection};
    let (mut frame, [first, second]) = fixture();
    let command = |letter, shift| Key::Command(Shortcut::new(letter, shift).unwrap());
    tab(&mut frame);
    assert!(frame.appkit_insert("Aé👩‍💻", None).unwrap());
    assert!(frame.appkit_editor_key(Key::Left, true, false));
    assert_eq!(
        frame.editor().unwrap().selection(),
        Selection {
            anchor: 14,
            caret: 3
        }
    );
    assert!(frame.appkit_editor_key(Key::Backspace, false, false));
    assert_eq!(frame.editor().unwrap().text(), "Aé");
    assert!(frame.appkit_editor_key(command('z', false), false, false));
    assert_eq!(frame.editor().unwrap().text(), "Aé👩‍💻");
    assert!(frame.appkit_editor_key(command('z', true), false, false));
    assert_eq!(frame.editor().unwrap().text(), "Aé");
    frame.local_text_line_edge(false, true);
    assert_eq!(
        frame.editor().unwrap().selection(),
        Selection {
            anchor: 3,
            caret: 0
        }
    );
    frame.appkit_mark("", None, None).unwrap();
    assert!(frame.appkit_editor_key(Key::Delete, false, false));
    assert!(
        frame.appkit_cancel(),
        "an empty visible mark can still own a session"
    );
    assert!(!frame.appkit_cancel());
    assert_eq!(frame.editor().unwrap().text(), "Aé");
    assert!(!frame.appkit_editor_key(Key::Tab(FocusDirection::Forward), false, false));
    tab(&mut frame);
    assert_eq!(frame.text_node(), Some(second));
    frame
        .input(Input::WindowFocused { focused: false }, false)
        .unwrap();
    assert!(!frame.appkit_editor_key(Key::Backspace, false, false));
    assert_eq!(
        frame.widgets.widgets.text_editor(first).unwrap().text(),
        "Aé"
    );
}

#[cfg(all(target_os = "macos", feature = "macos-native-shell-experiment"))]
#[test]
fn appkit_return_and_escape_keep_search_and_multiline_semantics_separate() {
    let (mut frame, [search, _]) = fixture_with_fields([
        TextField::search(64, "東京".into()).unwrap(),
        TextField::new(
            TextOptions {
                mode: crate::text::TextMode::MultiLine,
                ..TextOptions::default()
            },
            "one".into(),
        )
        .unwrap(),
    ]);
    tab(&mut frame);
    assert!(frame.appkit_editor_key(Key::Enter, false, true));
    assert!(frame.widgets.pending.is_none());
    assert!(frame.appkit_editor_key(Key::Enter, false, false));
    assert!(
        matches!(frame.widgets.pending.take(), Some(WidgetMessage::SearchSubmitted { node }) if node == search)
    );
    assert_eq!(frame.editor().unwrap().text(), "東京");
    assert!(frame.appkit_editor_key(Key::Escape, false, true));
    assert_eq!(frame.editor().unwrap().text(), "東京");
    assert!(frame.appkit_editor_key(Key::Escape, false, false));
    assert!(frame.editor().unwrap().text().is_empty());
    assert!(!frame.appkit_editor_key(Key::Escape, false, false));
    tab(&mut frame);
    assert!(frame.appkit_editor_key(Key::Enter, false, false));
    assert!(frame.editor().unwrap().text().contains('\n'));
    assert!(!matches!(
        frame.widgets.pending,
        Some(WidgetMessage::SearchSubmitted { .. })
    ));
}

#[cfg(all(target_os = "macos", feature = "macos-native-shell-experiment"))]
#[test]
fn appkit_clipboard_uses_the_desktop_service_and_drops_a_stale_window_request() {
    use crate::{input::Shortcut, text::TextClipboard};
    #[derive(Default)]
    struct Clip(Option<String>);
    impl TextClipboard for Clip {
        type Error = DesktopError;
        fn read_text(&mut self) -> Result<Option<String>, DesktopError> {
            Ok(self.0.clone())
        }
        fn write_text(&mut self, text: &str) -> Result<(), DesktopError> {
            self.0 = Some(text.into());
            Ok(())
        }
    }
    let (mut frame, [_, password]) = fixture_with_password(true);
    let mut host = NativeDesktopHost::default();
    let mut clip = Clip::default();
    frame.handler = Some(Box::new(|_, _, _, _| Ok(())));
    let command = |letter| Key::Command(Shortcut::new(letter, false).unwrap());
    tab(&mut frame);
    assert!(frame.appkit_insert("前橋後 😀", None).unwrap());
    assert!(frame.appkit_editor_key(command('a'), false, false));
    assert!(frame.appkit_editor_key(command('x'), false, false));
    host.dispatch_appkit(&mut frame, None, &mut clip).unwrap();
    assert_eq!(clip.0.as_deref(), Some("前橋後 😀"));
    assert!(frame.editor().unwrap().text().is_empty());
    assert!(frame.appkit_editor_key(command('v'), false, false));
    host.dispatch_appkit(&mut frame, None, &mut clip).unwrap();
    assert_eq!(frame.editor().unwrap().text(), "前橋後 😀");
    assert!(frame.appkit_editor_key(command('z'), false, false));
    assert!(frame.editor().unwrap().text().is_empty());
    assert!(frame.appkit_editor_key(command('v'), false, false));
    for focused in [false, true] {
        frame
            .input(Input::WindowFocused { focused }, false)
            .unwrap();
    }
    host.dispatch_appkit(&mut frame, None, &mut clip).unwrap();
    assert!(frame.editor().unwrap().text().is_empty());
    tab(&mut frame);
    assert!(frame.appkit_editor_key(command('a'), false, false));
    assert!(frame.appkit_editor_key(command('x'), false, false));
    host.dispatch_appkit(&mut frame, None, &mut clip).unwrap();
    assert_eq!(clip.0.as_deref(), Some("前橋後 😀"));
    assert_eq!(
        frame.widgets.widgets.text_editor(password).unwrap().text(),
        "private"
    );
    assert!(frame.appkit_snapshot().is_none());
    assert!(frame.appkit_editor_key(Key::Backspace, false, false));
    assert!(
        frame
            .widgets
            .widgets
            .text_editor(password)
            .unwrap()
            .text()
            .is_empty()
    );
}

#[cfg(all(target_os = "macos", feature = "macos-native-shell-experiment"))]
#[test]
fn appkit_batch_expires_the_native_context_even_when_original_focus_returns() {
    struct Clip;
    impl crate::text::TextClipboard for Clip {
        type Error = DesktopError;
        fn read_text(&mut self) -> Result<Option<String>, DesktopError> {
            Ok(None)
        }
        fn write_text(&mut self, _: &str) -> Result<(), DesktopError> {
            Ok(())
        }
    }
    let (mut frame, [first, second]) = fixture();
    tab(&mut frame);
    assert_eq!(frame.text_node(), Some(first));
    frame.preedit("ni", None);
    let epoch = frame.appkit_text_epoch().unwrap();
    let mut next = [second, first].into_iter();
    frame.handler = Some(Box::new(move |event, scene, _, _| {
        assert!(matches!(event, DesktopEvent::File(FileEvent::Dropped(_))));
        scene.set_focus(next.next()).unwrap();
        Ok(())
    }));
    let mut host = NativeDesktopHost::default();
    for path in ["/first", "/second"] {
        host.dispatch_appkit(&mut frame, Some(FileEvent::Dropped(path.into())), &mut Clip)
            .unwrap();
    }
    assert_eq!(frame.text_node(), Some(first));
    assert_ne!(frame.appkit_text_epoch(), Some(epoch));
    assert!(frame.editor().unwrap().display().marked.is_empty());
    assert!(frame.edit(Edit::Insert("fresh")).unwrap());
}

#[cfg(all(target_os = "macos", feature = "macos-native-shell-experiment"))]
#[test]
fn sheet_result_is_returned_once_to_the_initiating_callback() {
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
    let mut clipboard = Clip;
    let (mut frame, _) = fixture();
    let (mut other, _) = fixture();
    let mut host = NativeDesktopHost::default();
    let seen = Rc::new(Cell::new(0_u8));
    let received = seen.clone();
    let id = DialogId(17);
    let dialog = || FileDialog::Open {
        title: "Select Unicode file".to_owned(),
    };
    frame.handler = Some(Box::new(move |event, _, _, access| {
        assert!(access.capabilities().file_drop);
        match event {
            DesktopEvent::File(FileEvent::Dropped(path)) => {
                assert_eq!(path, PathBuf::from("/tmp/前橋後.txt"));
                access.request_file(id, dialog())?;
            }
            DesktopEvent::DialogComplete { id: actual, choice } => {
                assert_eq!(id, actual);
                assert_eq!(
                    choice,
                    FileChoice::Selected(PathBuf::from("/tmp/東京😀.txt"))
                );
                assert!(matches!(
                    access.request_file(id, dialog()),
                    Err(DesktopError::DialogPending)
                ));
                received.set(received.get() + 1);
            }
            _ => unreachable!(),
        }
        Ok(())
    }));
    let drop = FileEvent::Dropped(PathBuf::from("/tmp/前橋後.txt"));
    let outcome = host
        .dispatch_appkit(&mut frame, Some(drop), &mut clipboard)
        .unwrap();
    assert_eq!(outcome.sheet, Some((id, dialog())));
    assert!(outcome.window.is_none());
    assert_eq!(seen.get(), 0);
    assert!(
        host.dispatch_appkit(&mut other, None, &mut clipboard)
            .unwrap()
            .sheet
            .is_none()
    );
    host.complete_appkit(
        &mut frame,
        id,
        FileChoice::Selected(PathBuf::from("/tmp/東京😀.txt")),
        &mut clipboard,
    )
    .unwrap();
    assert!(
        host.dispatch_appkit(&mut frame, None, &mut clipboard)
            .unwrap()
            .sheet
            .is_none()
    );
    assert_eq!(seen.get(), 1);
}
