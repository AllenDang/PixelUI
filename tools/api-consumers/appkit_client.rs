//! Window-free use of the AppKit client's UTF-16 translation layer.
use pixelui::text::{
    Edit, Selection, TextEditor, TextError, TextOptions, Utf16Range, appkit::Client,
};

fn range(location: usize, length: usize) -> Utf16Range {
    Utf16Range { location, length }
}

fn existing_mark() -> Result<Client, TextError> {
    let mut editor = TextEditor::new(TextOptions::default(), "前橋後".into())?;
    let original = Selection {
        anchor: 3,
        caret: 6,
    }; // UTF-8 bytes in the editor
    editor.apply(Edit::Select(original))?;
    let session = editor.begin_ime()?;
    editor.preedit(session, "中😀", None, None)?;
    Ok(Client::new(editor))
}

fn main() -> Result<(), TextError> {
    let mut client = existing_mark()?;
    assert_eq!(client.committed(), "前橋後");
    let mark = client.snapshot();
    assert_eq!(mark.text, "前中😀後");
    assert_eq!(mark.marked, Some(range(1, 3)));

    // An explicit commit range is in UTF-16 units of the projected document.
    // Replace the emoji without losing the preceding uncommitted character.
    assert!(client.insert("文", Some(range(2, 2)))?);
    assert_eq!(client.committed(), "前中文後");
    assert!(client.snapshot().marked.is_none());
    assert!(client.edit(Edit::Undo)?);
    assert_eq!(client.committed(), "前橋後");
    assert_eq!(client.snapshot().selected, range(1, 1));
    assert!(!client.edit(Edit::Undo)?);
    Ok(())
}

#[test]
fn existing_mark_survives_invalid_utf16_and_commits_as_one_edit() {
    let mut client = existing_mark().unwrap();
    let before = client.snapshot();
    // In the mark 中😀, UTF-16 offset 2 splits the surrogate pair.
    let invalid = range(2, 1);
    assert_eq!(
        client.set_marked("文", None, Some(invalid)),
        Err(TextError::InvalidUtf16Range { range: invalid })
    );
    let after = client.snapshot();
    assert_eq!(
        (after.text, after.selected, after.marked),
        (before.text, before.selected, before.marked)
    );
    client.cancel();
    assert_eq!(client.committed(), "前橋後");
    assert_eq!(client.snapshot().selected, range(1, 1));
    assert!(!client.edit(Edit::Undo).unwrap());
    main().unwrap();
}

#[test]
fn context_opt_out_blocks_substring_but_is_not_snapshot_redaction() {
    let options = TextOptions {
        allow_context: false,
        ..TextOptions::default()
    };
    let client = Client::new(TextEditor::new(options, "例😀".into()).unwrap());
    assert_eq!(
        client.substring(range(0, 3)),
        Err(TextError::ContextUnavailable)
    );
    assert_eq!(client.snapshot().text, "例😀");
    assert_eq!(client.committed(), "例😀");
}
