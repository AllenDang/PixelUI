use super::*;
use crate::{
    scene::NodeSpec,
    text::TextOptions,
    widgets::{TextField, Theme, Widget},
};

fn fixture() -> (Panel, NodeId, NodeId) {
    let bounds = RectPx {
        left: 0,
        top: 0,
        right: 200,
        bottom: 80,
    };
    let mut scene = Scene::new(bounds).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let mut insert = |value: &str| {
        let node = scene
            .insert(NodeSpec {
                parent: None,
                bounds,
                fill: Rgba {
                    red: 0,
                    green: 0,
                    blue: 0,
                    alpha: 0,
                },
                visible: true,
                hit_testable: true,
                focusable: true,
            })
            .unwrap();
        widgets
            .bind(
                &scene,
                node,
                Widget::TextField(Box::new(
                    TextField::new(TextOptions::default(), value.into()).unwrap(),
                )),
            )
            .unwrap();
        node
    };
    let (a, b) = (insert("A"), insert("B"));
    let view = SceneWindow {
        options: WindowOptions::default(),
        scene,
        layout: None,
        background: Theme::default().workspace,
    };
    let panel = widget_panels(vec![WidgetWindow { view, widgets }])
        .unwrap()
        .pop()
        .unwrap();
    (panel, a, b)
}

fn text(panel: &Panel, node: NodeId) -> &str {
    panel
        .widgets
        .as_ref()
        .unwrap()
        .widgets
        .text_editor(node)
        .unwrap()
        .text()
}

#[test]
fn basic_window_callbacks_cancel_old_mark_and_drop_while_draining() {
    let (mut panel, a, b) = fixture();
    assert_eq!(
        panel.widgets.as_mut().unwrap().ime.focus(Some(a)),
        Some(true)
    );
    panel.editor_ime(Ime::Enabled);
    panel.editor_ime(Ime::Preedit("中文".into(), Some((3, 6))));
    assert_eq!(text(&panel, a), "A");
    let state = panel.widgets.as_mut().unwrap();
    assert!(state.widgets.text_field(a).unwrap().composing());
    state.cancel_text(&mut panel.model.scene, a);
    assert_eq!(state.ime.focus(Some(b)), Some(false));
    panel.editor_ime(Ime::Preedit("迟".into(), None));
    panel.editor_ime(Ime::Commit("迟".into()));
    panel.editor_ime(Ime::Disabled);
    panel.editor_ime(Ime::Commit("迟".into())); // B has not received Enabled.
    assert_eq!(text(&panel, a), "A");
    assert_eq!(text(&panel, b), "B");
    assert!(panel.widgets.as_ref().unwrap().pending.is_none());
    panel.editor_ime(Ime::Enabled);
    panel.editor_ime(Ime::Commit("中文".into())); // Commit without visible preedit.
    assert_eq!(text(&panel, b), "B中文");
    let state = panel.widgets.as_mut().unwrap();
    assert!(matches!(state.pending, Some(WidgetMessage::TextChanged { node, .. }) if node == b));
    state
        .widgets
        .edit_text(&mut panel.model.scene, b, Edit::Undo)
        .unwrap();
    assert_eq!(text(&panel, b), "B");
}

#[test]
fn clear_preedit_does_not_edit_the_document_or_undo_history() {
    let (mut panel, a, _) = fixture();
    panel.widgets.as_mut().unwrap().ime.focus(Some(a));
    panel.editor_ime(Ime::Enabled);
    panel.editor_ime(Ime::Preedit("测试".into(), Some((1, 3))));
    panel.editor_ime(Ime::Preedit(String::new(), None));
    let state = panel.widgets.as_mut().unwrap();
    assert!(!state.widgets.text_field(a).unwrap().composing());
    assert!(
        !state
            .widgets
            .edit_text(&mut panel.model.scene, a, Edit::Undo)
            .unwrap()
    );
    assert!(state.pending.is_none());
    assert_eq!(text(&panel, a), "A");
}

#[test]
fn selection_and_same_text_replacement_invalidate_context_without_text_changed() {
    let (mut panel, node, _) = fixture();
    let state = panel.widgets.as_mut().unwrap();
    let scene = &mut panel.model.scene;
    let before = state.widgets.text_editor(node).unwrap().revision();
    assert!(state.editor_command(scene, node, Shortcut::new('a', false).unwrap()));
    let selected = state.widgets.text_editor(node).unwrap();
    assert_ne!(selected.revision(), before);
    assert_eq!(
        selected.selection(),
        Selection {
            anchor: 0,
            caret: 1
        }
    );
    assert!(state.pending.is_none(), "select-all emitted TextChanged");

    let before = selected.revision();
    state.commit_text(scene, node, "A");
    let collapsed = state.widgets.text_editor(node).unwrap();
    assert_ne!(collapsed.revision(), before);
    assert_eq!(
        collapsed.selection(),
        Selection {
            anchor: 1,
            caret: 1
        }
    );
    assert!(
        state.pending.is_none(),
        "same-text IME commit emitted TextChanged"
    );

    state.commit_text(scene, node, "中");
    let editor = state.widgets.text_editor(node).unwrap();
    assert_eq!(editor.text(), "A中");
    assert!(
        matches!(state.pending.take(), Some(WidgetMessage::TextChanged { node: actual, revision }) if actual == node && revision == editor.revision())
    );
    assert!(state.editor_command(scene, node, Shortcut::new('z', false).unwrap()));
    assert!(
        matches!(state.pending.take(), Some(WidgetMessage::TextChanged { node: actual, .. }) if actual == node)
    );
    assert_eq!(state.widgets.text_editor(node).unwrap().text(), "A");
}

#[test]
fn candidate_geometry_follows_focus_move_resize_and_scale_without_committing() {
    let (mut panel, a, b) = fixture();
    let a_bounds = RectPx {
        left: 4,
        top: 1,
        right: 145,
        bottom: 35,
    };
    let b_bounds = RectPx {
        left: 10,
        top: 38,
        right: 98,
        bottom: 76,
    };
    panel.model.scene.set_bounds(a, a_bounds).unwrap();
    panel.model.scene.set_bounds(b, b_bounds).unwrap();
    panel.widgets.as_mut().unwrap().ime.focus(Some(a));
    panel.editor_ime(Ime::Enabled);
    panel.editor_ime(Ime::Preedit("汉字👩‍💻".into(), None));
    let state = panel.widgets.as_mut().unwrap();
    let first = state.candidate_anchor(&panel.model.scene, 1.).unwrap();
    assert_eq!(first.intersect(a_bounds), Some(first));
    state.cancel_text(&mut panel.model.scene, a);
    assert_eq!(state.ime.focus(Some(b)), Some(false));
    assert!(state.candidate_anchor(&panel.model.scene, 1.).is_none());
    panel.editor_ime(Ime::Disabled);
    panel.editor_ime(Ime::Enabled);
    // Preedit extends past the viewport and must scroll the caret into B.
    panel.editor_ime(Ime::Preedit(
        "候选文本很长，可以滚动并保持焦点".into(),
        None,
    ));
    let state = panel.widgets.as_mut().unwrap();
    let original = state.candidate_anchor(&panel.model.scene, 1.).unwrap();
    assert_eq!(original.intersect(b_bounds), Some(original));
    assert!(original.left > first.left || original.top > first.top);
    let resized = RectPx {
        left: 25,
        top: 24,
        right: 80,
        bottom: 71,
    };
    panel.model.scene.set_bounds(b, resized).unwrap();
    for scale in [1.25, 2.] {
        let anchor = state.candidate_anchor(&panel.model.scene, scale).unwrap();
        assert_eq!(anchor.intersect(resized), Some(anchor));
        assert_ne!(anchor, original);
    }
    assert_eq!(text(&panel, a), "A");
    assert_eq!(text(&panel, b), "B");
    panel.editor_ime(Ime::Preedit(String::new(), None));
    assert_eq!(text(&panel, b), "B");
    panel.editor_ime(Ime::Commit("汉字".into()));
    assert_eq!(text(&panel, b), "B汉字");
    panel
        .widgets
        .as_mut()
        .unwrap()
        .widgets
        .edit_text(&mut panel.model.scene, b, Edit::Undo)
        .unwrap();
    assert_eq!(text(&panel, b), "B");
}
