use super::*;

fn editor(text: &str) -> TextEditor {
    TextEditor::new(TextOptions::default(), text.into()).unwrap()
}

fn range(start: usize, end: usize) -> ByteRange {
    ByteRange { start, end }
}

#[test]
fn native_round_trip_rejects_surrogate_and_utf8_splits() {
    let text = "前😀橋";
    let native = Utf16Range {
        location: 1,
        length: 2,
    };
    assert_eq!(utf16_to_bytes(text, native), Ok(range(3, 7)));
    assert_eq!(bytes_to_utf16(text, range(3, 7)), Ok(native));
    let split = Utf16Range {
        location: 2,
        length: 1,
    };
    assert_eq!(
        utf16_to_bytes(text, split),
        Err(TextError::InvalidUtf16Range { range: split })
    );
    let overflow = Utf16Range {
        location: usize::MAX,
        length: 3,
    };
    assert_eq!(
        utf16_to_bytes(text, overflow),
        Err(TextError::InvalidUtf16Range { range: overflow })
    );
    assert_eq!(
        bytes_to_utf16(text, range(4, 7)),
        Err(TextError::InvalidByteRange { range: range(4, 7) })
    );
}

#[test]
fn marked_replacement_can_differ_from_selection_and_commit_undo_is_one_unit() {
    let mut editor = editor("前😀橋後");
    let revision = editor.revision();
    let session = editor.begin_ime().unwrap();
    let replacement = VersionedRange {
        revision,
        range: utf16_to_bytes(
            editor.text(),
            Utf16Range {
                location: 3,
                length: 1,
            },
        )
        .unwrap(),
    };
    editor
        .preedit(session, "はし", Some(range(3, 6)), Some(replacement))
        .unwrap();
    assert_eq!(editor.revision(), revision);
    assert_eq!(editor.text(), "前😀橋後");
    let display = editor.display();
    assert_eq!(
        (display.before, display.marked, display.after, display.caret),
        ("前😀", "はし", "後", Some(13))
    );
    assert_eq!(
        editor.apply(Edit::Insert("x")),
        Err(TextError::CompositionActive)
    );
    editor.preedit(session, "", None, None).unwrap();
    assert!(editor.commit_ime(session, "箸", None).unwrap());
    assert_eq!(editor.text(), "前😀箸後");
    assert_eq!(
        editor.commit_ime(session, "duplicate", None),
        Err(TextError::StaleSession)
    );
    assert!(editor.apply(Edit::Undo).unwrap());
    assert_eq!(editor.text(), "前😀橋後");
    assert!(!editor.apply(Edit::Undo).unwrap());
    assert!(editor.apply(Edit::Redo).unwrap());
    assert_eq!(editor.text(), "前😀箸後");
}

#[test]
fn surrounding_context_preserves_selection_and_rejects_stale_revisions() {
    let mut a = editor("あ前😀橋後い");
    let mut b = editor("無");
    let old = a.revision();
    a.apply(Edit::Select(Selection {
        anchor: 10,
        caret: 13,
    }))
    .unwrap();
    let session = a.begin_ime().unwrap();
    let b_session = b.begin_ime().unwrap();
    assert_eq!(a.cancel_ime(b_session), Err(TextError::StaleSession));
    let snapshot = a.context(session, 9).unwrap();
    assert!(snapshot.text.len() <= 9);
    assert_eq!(
        &snapshot.text[snapshot.selection.start..snapshot.selection.end],
        "橋"
    );
    assert_eq!(snapshot.base + snapshot.selection.start, 10);
    assert_eq!(
        a.commit_ime(
            session,
            "箸",
            Some(VersionedRange {
                revision: old,
                range: range(10, 13)
            })
        ),
        Err(TextError::StaleRevision)
    );
    a.preedit(session, "候補", None, None).unwrap();
    assert_eq!(a.display().caret, None);
    a.cancel_ime(session).unwrap();
    assert_eq!(a.text(), "あ前😀橋後い");
    assert!(!a.apply(Edit::Undo).unwrap());
    let opts = TextOptions {
        allow_context: false,
        ..TextOptions::default()
    };
    let mut private = TextEditor::new(opts, "非公開".into()).unwrap();
    let session = private.begin_ime().unwrap();
    assert!(matches!(
        private.context(session, 20),
        Err(TextError::ContextUnavailable)
    ));
}

#[test]
fn rejects_a_foreign_revision_even_with_the_current_local_ime_session() {
    let a = editor("abc");
    let mut b = editor("xyz");
    let session = b.begin_ime().unwrap();
    let range = range(0, 1);
    let foreign = Some(VersionedRange {
        revision: a.revision(),
        range,
    });
    let local = Some(VersionedRange {
        revision: b.revision(),
        range,
    });
    assert_eq!(
        b.preedit(session, "前", None, foreign),
        Err(TextError::StaleRevision)
    );
    assert_eq!(
        b.commit_ime(session, "前", foreign),
        Err(TextError::StaleRevision)
    );
    assert_eq!(b.text(), "xyz");
    assert!(b.commit_ime(session, "後", local).unwrap());
    assert_eq!(b.text(), "後yz");
    assert!(b.apply(Edit::Undo).unwrap());
    assert_eq!(b.text(), "xyz");
}

#[test]
fn movement_and_deletion_preserve_whole_graphemes() {
    let mut editor = editor("中e\u{301}👩\u{200d}💻");
    assert_eq!(
        editor.apply(Edit::Select(Selection {
            anchor: 4,
            caret: 4
        })),
        Err(TextError::NotGraphemeBoundary { index: 4 })
    );
    editor
        .apply(Edit::Move {
            direction: Direction::Backward,
            extend: true,
        })
        .unwrap();
    let selection = editor.selection().range();
    assert_eq!(
        &editor.text()[selection.start..selection.end],
        "👩\u{200d}💻"
    );
    editor.apply(Edit::Delete(Direction::Backward)).unwrap();
    editor.apply(Edit::Delete(Direction::Backward)).unwrap();
    assert_eq!(editor.text(), "中");
}

#[test]
fn bounded_history_evicts_edits_and_an_oversized_edit_is_a_barrier() {
    let options = TextOptions {
        undo_entries: 2,
        undo_bytes: 2,
        ..TextOptions::default()
    };
    let mut editor = TextEditor::new(options, String::new()).unwrap();
    for text in ["a", "b", "c"] {
        editor.apply(Edit::Insert(text)).unwrap();
    }
    assert!(editor.apply(Edit::Undo).unwrap());
    assert!(editor.apply(Edit::Undo).unwrap());
    assert_eq!(editor.text(), "a");
    assert!(!editor.apply(Edit::Undo).unwrap());
    assert!(editor.apply(Edit::Redo).unwrap());
    editor.apply(Edit::Insert("中")).unwrap();
    assert!(!editor.apply(Edit::Undo).unwrap());
    assert!(!editor.apply(Edit::Redo).unwrap());
    assert_eq!(editor.text(), "ab中");
}

#[derive(Default)]
struct Clipboard {
    value: Option<String>,
    rejected: bool,
}

impl TextClipboard for Clipboard {
    type Error = &'static str;
    fn read_text(&mut self) -> Result<Option<String>, Self::Error> {
        Ok(self.value.clone())
    }
    fn write_text(&mut self, text: &str) -> Result<(), Self::Error> {
        if self.rejected {
            return Err("offline");
        }
        self.value = Some(text.into());
        Ok(())
    }
}

#[test]
fn failed_cut_is_atomic_and_paste_normalizes_native_newlines() {
    let mut single = editor("橋");
    single
        .apply(Edit::Select(Selection {
            anchor: 0,
            caret: 3,
        }))
        .unwrap();
    let mut clipboard = Clipboard {
        rejected: true,
        value: None,
    };
    assert_eq!(
        single.clipboard(ClipboardAction::Cut, &mut clipboard),
        Err(ClipboardError::Service("offline"))
    );
    assert_eq!(single.text(), "橋");
    clipboard.rejected = false;
    assert!(
        single
            .clipboard(ClipboardAction::Cut, &mut clipboard)
            .unwrap()
    );
    assert_eq!(single.text(), "");
    assert_eq!(clipboard.value.as_deref(), Some("橋"));
    clipboard.value = Some("前\r\n後\rい".into());
    assert_eq!(
        single.clipboard(ClipboardAction::Paste, &mut clipboard),
        Err(ClipboardError::Editor(TextError::InvalidCharacter))
    );
    let mut multi = TextEditor::new(
        TextOptions {
            mode: TextMode::MultiLine,
            ..TextOptions::default()
        },
        String::new(),
    )
    .unwrap();
    assert!(
        multi
            .clipboard(ClipboardAction::Paste, &mut clipboard)
            .unwrap()
    );
    assert_eq!(multi.text(), "前\n後\nい");
}
