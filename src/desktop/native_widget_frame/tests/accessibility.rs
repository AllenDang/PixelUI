use super::*;

#[cfg(feature = "accessibility")]
#[test]
fn ax_focus_moves_the_real_caret_and_keeps_sensitive_text_out_of_snapshot() {
    use accesskit::{Action, ActionRequest, NodeId as AxId, Role, TreeId};
    let (mut frame, [first, second]) = fixture_with_password(true);
    tab(&mut frame);
    frame.preedit("ni", Some((2, 2)));
    assert_eq!(
        frame.accessibility_tree().unwrap().focus,
        AxId(first.a11y_number())
    );
    frame.accessibility_action(ActionRequest {
        action: Action::Focus,
        target_tree: TreeId::ROOT,
        target_node: AxId(second.a11y_number()),
        data: None,
    });
    assert!(frame.text_node().is_none());
    assert!(
        frame
            .widgets
            .widgets
            .text_editor(first)
            .unwrap()
            .display()
            .marked
            .is_empty()
    );
    assert!(!frame.commit("engine"));
    assert!(frame.type_character('x'));
    assert_eq!(
        frame.widgets.widgets.text_editor(second).unwrap().text(),
        "privatex"
    );
    let tree = frame.accessibility_tree().unwrap();
    assert_eq!(tree.focus, AxId(second.a11y_number()));
    let (_, node) = tree.nodes.iter().find(|(id, _)| *id == tree.focus).unwrap();
    assert_eq!(node.role(), Role::PasswordInput);
    assert!(!node.value().unwrap_or_default().contains("private"));
    frame
        .input(Input::WindowFocused { focused: false }, false)
        .unwrap();
    assert_eq!(frame.accessibility_tree().unwrap().focus, AxId(0));
}

#[cfg(feature = "accessibility")]
#[test]
fn background_ax_focus_supersedes_remembered_focus_on_the_next_activation() {
    use accesskit::{Action, ActionRequest, NodeId as AxId, TreeId};
    let (mut frame, [first, second]) = fixture_with_password(false);
    let (mut other, [other_node, _]) = fixture_with_password(false);
    tab(&mut frame);
    assert_eq!(frame.text_node(), Some(first));
    frame
        .input(Input::WindowFocused { focused: false }, false)
        .unwrap();
    tab(&mut other);
    assert_eq!(other.text_node(), Some(other_node));
    frame.accessibility_action(ActionRequest {
        action: Action::Focus,
        target_tree: TreeId::ROOT,
        target_node: AxId(second.a11y_number()),
        data: None,
    });
    assert_eq!(frame.accessibility_tree().unwrap().focus, AxId(0));
    assert_eq!(frame.text_node(), None);
    assert_eq!(other.text_node(), Some(other_node));
    other
        .input(Input::WindowFocused { focused: false }, false)
        .unwrap();
    frame
        .input(Input::WindowFocused { focused: true }, false)
        .unwrap();
    assert_eq!(
        frame.accessibility_tree().unwrap().focus,
        AxId(second.a11y_number())
    );
    assert_eq!(frame.text_node(), Some(second));
}
