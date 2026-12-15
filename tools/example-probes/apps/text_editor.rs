use pixelui::text::{Direction, Edit, Selection, TextEditor, TextError, TextOptions};

fn main() -> Result<(), TextError> {
    let mut editor = TextEditor::new(TextOptions::default(), String::from("前橋後"))?;
    editor.apply(Edit::Select(Selection {
        anchor: 3,
        caret: 6,
    }))?;
    let word = "箸";
    editor.apply(Edit::Insert(word))?;
    assert_eq!(editor.text(), format!("前{word}後"));
    editor.apply(Edit::Undo)?;
    assert_eq!(editor.text(), "前橋後");
    editor.apply(Edit::Move {
        direction: Direction::Forward,
        extend: false,
    })?;
    assert_eq!(editor.selection().caret, 6);
    Ok(())
}

#[test]
fn unicode_edit_and_undo_leave_invalid_utf8_offsets_unapplied() {
    main().unwrap();
    let mut editor = TextEditor::new(TextOptions::default(), String::from("前橋後")).unwrap();
    let selection = editor.selection();
    let revision = editor.revision();
    // Offset 4 is in the middle of the three UTF-8 bytes for 橋.
    let result = editor.apply(Edit::Select(Selection {
        anchor: 3,
        caret: 4,
    }));
    assert!(matches!(result, Err(TextError::InvalidByteRange { .. })));
    assert_eq!(editor.text(), "前橋後");
    assert_eq!(editor.selection(), selection);
    assert_eq!(editor.revision(), revision);
}
