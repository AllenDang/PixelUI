//! Whole-value editing shared by the experimental native transports.
use super::*;
use crate::text::Edit;

pub(super) fn configure(node: &mut Node, field: &TextField) {
    if field.is_password() {
        return;
    }
    if field.composing() {
        node.set_read_only();
    } else {
        node.add_action(Action::SetValue);
    }
}

pub(super) fn replace(
    field: &mut TextField,
    scene: &mut Scene,
    node: NodeId,
    request: ActionRequest,
) -> Option<WidgetMessage> {
    if request.action != Action::SetValue || field.is_password() || field.composing() {
        return None;
    }
    let Some(ActionData::Value(value)) = request.data else {
        return None;
    };
    let before = field.editor().last_document_edit();
    if !field.apply(Edit::ReplaceAll(&value)).ok()? {
        return None;
    }
    scene.invalidate_content(node);
    if field.editor().last_document_edit() == before {
        return None;
    }
    Some(WidgetMessage::TextChanged {
        node,
        revision: field.editor().revision(),
    })
}
