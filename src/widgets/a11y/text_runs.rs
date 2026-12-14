//! Logical text runs for the Linux shell comparison. No fabricated visual boxes.
use super::*;
use crate::text::TextEditor;
use accesskit::{TextPosition, TextSelection};
use unicode_segmentation::UnicodeSegmentation;

const TAG: u64 = 1 << 62;
const LINE_BITS: u32 = 30;

pub(super) fn project(nodes: &mut Vec<(AxId, Node)>, index: usize, field: &TextField) {
    if field.is_password() {
        return;
    }
    let field_id = nodes[index].0.0;
    if field_id >= 1 << (62 - LINE_BITS) {
        return;
    }
    let editor = field.editor();
    let mut runs = Vec::new();
    let mut base = 0;
    let selection = editor.selection();
    let (mut anchor, mut focus) = (None, None);
    for (line, value) in logical_lines(editor).enumerate() {
        if line >= 1 << LINE_BITS {
            return;
        }
        let id = AxId(TAG | (field_id << LINE_BITS) | line as u64);
        let mut lengths = Vec::new();
        let mut end = base;
        for cluster in value.graphemes(true) {
            let Ok(length) = u8::try_from(cluster.len()) else {
                // AccessKit 0.25 character lengths are bytes stored in u8.
                // Keep the normal field value but don't split its editing unit.
                return;
            };
            position(&mut anchor, selection.anchor, end, id, lengths.len());
            position(&mut focus, selection.caret, end, id, lengths.len());
            lengths.push(length);
            end += usize::from(length);
        }
        if !value.ends_with('\n') {
            position(&mut anchor, selection.anchor, end, id, lengths.len());
            position(&mut focus, selection.caret, end, id, lengths.len());
        }
        let mut run = Node::new(Role::TextRun);
        run.set_value(value);
        run.set_character_lengths(lengths);
        runs.push((id, run));
        base = end;
    }
    let parent = &mut nodes[index].1;
    if let (Some(anchor), Some(focus)) = (anchor, focus) {
        parent.set_text_selection(TextSelection { anchor, focus });
    }
    text_value::configure(parent, field);
    parent.set_children(runs.iter().map(|&(id, _)| id).collect::<Vec<_>>());
    nodes.extend(runs);
}

fn logical_lines(editor: &TextEditor) -> impl Iterator<Item = &str> {
    let value = editor.text();
    value
        .split_inclusive('\n')
        .chain((value.is_empty() || value.ends_with('\n')).then_some(""))
}

fn position(
    slot: &mut Option<TextPosition>,
    target: usize,
    offset: usize,
    node: AxId,
    index: usize,
) {
    if target == offset {
        *slot = Some(TextPosition {
            node,
            character_index: index,
        });
    }
}
