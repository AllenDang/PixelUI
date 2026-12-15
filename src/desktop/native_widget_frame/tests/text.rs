use super::*;

#[test]
fn focus_switch_cancels_retained_mark_and_moves_the_original_caret_anchor() {
    let (mut frame, [first, second]) = fixture();
    tab(&mut frame);
    assert_eq!(frame.text_node(), Some(first));
    let (_, normal) = frame.candidate_anchor().unwrap();
    assert_eq!(normal, 1.);
    frame.preedit("ni", Some((2, 2)));
    assert_eq!(frame.editor().unwrap().display().marked, "ni");
    assert!(frame.editor().unwrap().text().is_empty());
    let before = frame.candidate_anchor().unwrap().0;
    tab(&mut frame);
    assert_eq!(frame.text_node(), Some(second));
    assert!(frame.candidate_anchor().unwrap().0.top > before.top);
    let original = frame.widgets.widgets.text_editor(first).unwrap();
    assert!(original.text().is_empty() && original.display().marked.is_empty());
    assert!(frame.commit("你好"));
    frame
        .resize(
            ExtentPx {
                width: 400,
                height: 200,
            },
            2.,
        )
        .unwrap();
    let (anchor, scale) = frame.candidate_anchor().unwrap();
    assert_eq!(scale, 2.);
    assert!(anchor.top > before.top * 2);
    assert_eq!(frame.editor().unwrap().text(), "你好");
    frame
        .input(Input::WindowFocused { focused: false }, false)
        .unwrap();
    assert!(frame.candidate_anchor().is_none());
    assert!(!frame.commit("must not reach an unfocused field"));
}

#[test]
fn native_resize_that_clips_the_editor_retires_its_active_mark() {
    let (mut frame, [first, _]) = fixture();
    frame.model.layout = None;
    frame
        .model
        .scene
        .set_bounds(
            first,
            RectPx {
                left: 80,
                top: 0,
                right: 120,
                bottom: 29,
            },
        )
        .unwrap();
    tab(&mut frame);
    assert_eq!(frame.text_node(), Some(first));
    frame.preedit("ni", Some((2, 2)));
    frame
        .resize(
            ExtentPx {
                width: 60,
                height: 100,
            },
            1.,
        )
        .unwrap();
    assert_eq!(frame.text_node(), None);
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
    frame
        .resize(
            ExtentPx {
                width: 200,
                height: 100,
            },
            1.,
        )
        .unwrap();
    tab(&mut frame);
    assert!(frame.edit(Edit::Insert("new")).unwrap());
    frame.preedit("hao", Some((3, 3)));
    assert!(frame.commit("好"));
    assert_eq!(frame.editor().unwrap().text(), "new好");
}
