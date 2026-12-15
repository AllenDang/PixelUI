//! A cut is a conditional edit, not a side effect of sending a clipboard request.

use super::*;
use crate::{
    desktop::WidgetPanel,
    scene::{NodeId, Scene},
    text::{ClipboardWrite, Direction, Edit, Revision, Selection},
};

pub(in crate::desktop) struct DeferredCut {
    node: NodeId,
    focus_version: u64,
    revision: Revision,
    selection: Selection,
    write: ClipboardWrite,
}

impl WidgetPanel {
    pub(in crate::desktop) fn ready_clipboard_cut(&self) -> bool {
        self.cut
            .as_ref()
            .is_some_and(|cut| cut.write.confirmed().is_some())
    }

    pub(super) fn begin_clipboard_cut(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        access: &mut DesktopAccess<'_>,
    ) {
        let Some(field) = self
            .widgets
            .text_field(node)
            .filter(|field| !field.is_password())
        else {
            return;
        };
        let editor = field.editor();
        let Ok(Some(text)) = editor.cut_text() else {
            return;
        };
        let Ok(write) = access.publish_text(text) else {
            return;
        };
        self.cut = Some(DeferredCut {
            node,
            focus_version: scene.focus_version(),
            revision: editor.revision(),
            selection: editor.selection(),
            write,
        });
        if self.pending.is_none() {
            self.finish_clipboard_cut(scene);
        }
    }

    pub(in crate::desktop) fn finish_clipboard_cut(&mut self, scene: &mut Scene) {
        self.finish_clipboard_cut_checked(scene, |_| true);
    }

    pub(in crate::desktop) fn finish_clipboard_cut_checked(
        &mut self,
        scene: &mut Scene,
        authorize: impl FnOnce(&ClipboardWrite) -> bool,
    ) {
        if self.pending.is_some() || self.ime.clipboard.is_some() || !self.ready_clipboard_cut() {
            return;
        }
        let cut = self.cut.take().expect("resolved publication");
        if cut.write.confirmed() != Some(true)
            || scene.focus() != Some(cut.node)
            || scene.focus_version() != cut.focus_version
            || !authorize(&cut.write)
        {
            return;
        }
        let Some(field) = self
            .widgets
            .text_field(cut.node)
            .filter(|field| !field.composing() && !field.is_password())
        else {
            return;
        };
        let editor = field.editor();
        if editor.revision() != cut.revision || editor.selection() != cut.selection {
            return;
        }
        let before = editor.last_document_edit();
        if self
            .widgets
            .edit_text(scene, cut.node, Edit::Delete(Direction::Forward))
            .unwrap_or(false)
        {
            self.edited(scene, cut.node, before);
        }
    }
}
