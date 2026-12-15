use super::*;

fn r(location: usize, length: usize) -> Utf16Range {
    Utf16Range { location, length }
}

fn client(document: &str) -> Client {
    Client::new(TextEditor::new(TextOptions::default(), document.into()).unwrap())
}

#[test]
fn client_inherits_the_existing_editor_transaction() {
    let mut editor = TextEditor::new(TextOptions::default(), "前橋後".into()).unwrap();
    editor
        .apply(Edit::Select(Selection {
            anchor: 3,
            caret: 6,
        }))
        .unwrap();
    let session = editor.begin_ime().unwrap();
    editor.preedit(session, "中😀", None, None).unwrap();
    let mut client = Client::new(editor);
    assert_eq!(client.snapshot().text, "前中😀後");
    client.set_marked("文", None, Some(r(1, 2))).unwrap();
    assert_eq!(client.snapshot().text, "前中文後");
    client.cancel();
    assert_eq!(client.committed(), "前橋後");
    assert_eq!(client.snapshot().selected, r(1, 1));
    assert!(!client.edit(Edit::Undo).unwrap());
}

#[test]
fn selection_context_mark_commit_and_undo_do_not_touch_neighbors() {
    let mut client = client("前【橋】後");
    client
        .edit(Edit::Select(Selection {
            anchor: 6,
            caret: 9,
        }))
        .unwrap();
    assert_eq!(client.snapshot().selected, r(2, 1));
    assert_eq!(client.substring(r(1, 8)), Ok(("【橋】後".into(), r(1, 4))));
    client.set_marked("はし", Some(r(0, 2)), None).unwrap();
    assert_eq!(client.committed(), "前【橋】後");
    let current = client.snapshot();
    assert_eq!(current.text, "前【はし】後");
    assert_eq!(current.marked, Some(r(2, 2)));
    assert_eq!(current.selected, r(2, 2));
    client.insert("箸", Some(r(2, 2))).unwrap();
    assert_eq!(client.committed(), "前【箸】後");
    client.edit(Edit::Undo).unwrap();
    assert_eq!(client.committed(), "前【橋】後");
    assert_eq!(client.snapshot().selected, r(2, 1));
    assert!(!client.edit(Edit::Undo).unwrap());
}

#[test]
fn partial_mark_update_uses_local_offsets_and_native_surrogates() {
    let mut client = client("前【橋】後");
    client
        .set_marked("あ😀う", Some(r(3, 0)), Some(r(2, 1)))
        .unwrap();
    assert_eq!(
        client.set_marked("い", None, Some(r(2, 1))),
        Err(TextError::InvalidUtf16Range { range: r(2, 1) })
    );
    assert_eq!(client.snapshot().text, "前【あ😀う】後");
    client
        .set_marked("い", Some(r(1, 0)), Some(r(1, 2)))
        .unwrap();
    assert_eq!(client.snapshot().selected, r(4, 0));
    assert_eq!(client.snapshot().text, "前【あいう】後");
    client.insert("え", Some(r(3, 1))).unwrap();
    assert_eq!(client.committed(), "前【あえう】後");
    client.edit(Edit::Undo).unwrap();
    assert_eq!(client.committed(), "前【橋】後");
}

#[test]
fn explicit_commit_without_mark_cancel_and_unmark_are_distinct() {
    let mut client = client("前橋後");
    client.insert("箸", Some(r(1, 1))).unwrap();
    assert_eq!(client.committed(), "前箸後");
    client.set_marked("候補", None, Some(r(1, 1))).unwrap();
    assert_eq!(
        client.insert("遠い", Some(r(4, 0))),
        Err(TextError::CompositionActive)
    );
    client.cancel();
    assert_eq!(client.committed(), "前箸後");
    assert!(!client.unmark().unwrap());
    client.set_marked("橋", None, Some(r(1, 1))).unwrap();
    assert!(client.unmark().unwrap());
    assert_eq!(client.committed(), "前橋後");
}
