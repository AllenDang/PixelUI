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
