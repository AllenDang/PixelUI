//! Connect text-input-v3 to the production TextField, rather than a shadow document.
use super::{
    Batch, CONTEXT_BYTES, ChangeCause, ContentHint, ContentPurpose, Event, Snapshot,
    ZwpTextInputV3, in_session,
};
use crate::Result;
#[cfg(feature = "shell-fixtures")]
use crate::{PEER_TITLE, TITLE};
use pixelui::{
    desktop::NativeWidgetFrame,
    input::{Key, Shortcut},
    scene::NodeId,
    text::{ByteRange, Edit, Revision},
};

pub(crate) struct WidgetNative {
    input: ZwpTextInputV3,
    #[cfg(feature = "shell-fixtures")]
    trace_fixture: bool,
    entered: Option<usize>,
    focused: Option<NodeId>,
    serial: u32,
    enable_serial: u32,
    cursor: Option<(i32, i32, i32, i32)>,
    #[cfg(feature = "gallery-fractional-probe")]
    viewport_axes: Option<(f64, f64)>,
    batch: Batch,
    surrounding: Option<Snapshot>,
    deferred: Option<(Revision, bool)>,
}
impl WidgetNative {
    pub fn new(
        input: ZwpTextInputV3,
        #[cfg(feature = "shell-fixtures")] trace_fixture: bool,
    ) -> Self {
        Self {
            input,
            #[cfg(feature = "shell-fixtures")]
            trace_fixture,
            entered: None,
            focused: None,
            serial: 0,
            enable_serial: 0,
            cursor: None,
            #[cfg(feature = "gallery-fractional-probe")]
            viewport_axes: None,
            batch: Batch::default(),
            surrounding: None,
            deferred: None,
        }
    }
    pub fn entered(&self) -> Option<usize> {
        self.entered
    }
    fn commit(&mut self) {
        self.serial = self.serial.wrapping_add(1);
        self.input.commit();
    }
    fn disable(&mut self) {
        self.batch = Batch::default();
        self.cursor = None;
        self.surrounding = None;
        self.deferred = None;
        if self.focused.take().is_some() {
            self.input.disable();
            self.commit();
        }
    }
    pub fn leave(&mut self, id: usize, frame: Option<&mut NativeWidgetFrame>) {
        if self.entered != Some(id) {
            return;
        }
        if let Some(frame) = frame
            && self.focused.is_some()
            && frame.text_node() == self.focused
        {
            frame.preedit("", None);
        }
        self.entered = None;
        self.disable();
    }
    pub fn refresh(&mut self, id: usize, frame: &mut NativeWidgetFrame) {
        self.refresh_from(id, frame, ChangeCause::Other);
    }

    #[cfg(feature = "gallery-fractional-probe")]
    pub fn set_viewport_axes(&mut self, axes: Option<(f64, f64)>) {
        self.viewport_axes = axes;
    }

    fn refresh_from(&mut self, id: usize, frame: &mut NativeWidgetFrame, cause: ChangeCause) {
        if self.entered != Some(id) {
            return;
        }
        let node = frame.text_node();
        if self.focused == node
            && let Some((observed, external)) = &mut self.deferred
        {
            if let Some(editor) = frame.editor()
                && editor.revision() != *observed
            {
                *observed = editor.revision();
                *external = true;
            }
            return;
        }
        let has_context = frame.ime_surrounding(CONTEXT_BYTES).is_some();
        let context_changed = self.focused.is_some() && self.surrounding.is_some() != has_context;
        if self.focused != node || context_changed {
            self.disable();
        }
        if node.is_none() {
            return;
        }
        let began = self.focused != node;
        if began {
            self.focused = node;
            self.input.enable();
            self.input
                .set_content_type(ContentHint::None, ContentPurpose::Normal);
        }
        let mut advertised = false;
        if let (Some(context), Some(editor)) =
            (frame.ime_surrounding(CONTEXT_BYTES), frame.editor())
            && self
                .surrounding
                .is_none_or(|sent| sent.revision != context.revision)
        {
            let selection = editor.selection();
            self.input.set_surrounding_text(
                context.text.into(),
                (selection.caret - context.base) as i32,
                (selection.anchor - context.base) as i32,
            );
            if !began && cause == ChangeCause::Other {
                self.input.set_text_change_cause(cause);
            }
            self.surrounding = Some(Snapshot {
                serial: self.serial.wrapping_add(1),
                range: ByteRange {
                    start: context.base,
                    end: context.base + context.text.len(),
                },
                revision: context.revision,
            });
            advertised = true;
        }
        let cursor = frame.candidate_anchor().map(|(area, factor)| {
            #[cfg(feature = "gallery-fractional-probe")]
            let (sx, sy) = self.viewport_axes.unwrap_or((factor, factor));
            #[cfg(not(feature = "gallery-fractional-probe"))]
            let (sx, sy) = (factor, factor);
            let x = (f64::from(area.left) / sx).floor() as i32;
            let y = (f64::from(area.top) / sy).floor() as i32;
            let right = (f64::from(area.right) / sx).ceil() as i32;
            let bottom = (f64::from(area.bottom) / sy).ceil() as i32;
            (x, y, right - x, bottom - y)
        });
        let moved = self.cursor != cursor;
        if moved && let Some((x, y, w, h)) = cursor {
            self.input.set_cursor_rectangle(x, y, w, h);
        }
        self.cursor = cursor;
        if began || moved || advertised {
            self.commit();
            if began {
                self.enable_serial = self.serial;
            }
        }
    }
    pub fn event(
        &mut self,
        event: Event,
        id: Option<usize>,
        mut frame: Option<&mut NativeWidgetFrame>,
    ) -> Result<()> {
        match event {
            Event::Enter { .. } => {
                self.disable();
                self.entered = id;
                if let (Some(id), Some(frame)) = (id, frame) {
                    self.refresh(id, frame);
                }
            }
            Event::Leave { .. } => {
                if let Some(id) = id {
                    self.leave(id, frame);
                }
            }
            event => {
                let (Some(id), Some(frame), Some(node)) = (id, frame.as_mut(), self.focused) else {
                    return Ok(());
                };
                if self.entered != Some(id) || frame.text_node() != Some(node) {
                    return Ok(());
                }
                if let Some(Event::Done { serial }) = self.batch.stage(event) {
                    let batch = std::mem::take(&mut self.batch);
                    if !in_session(serial, self.enable_serial, self.serial) {
                        return Ok(());
                    }
                    let current = serial == self.serial;
                    let byte_range = if batch.delete != (0, 0) {
                        self.surrounding
                            .filter(|sent| in_session(serial, sent.serial, self.serial))
                            .and_then(|sent| sent.replacement(frame.editor()?, batch.delete).ok())
                    } else {
                        None
                    };
                    // A stale or partial deletion must not apply its associated
                    // commit as an insertion at an unrelated caret position.
                    if batch.delete != (0, 0) && byte_range.is_none() {
                        if current {
                            self.deferred = None;
                            self.refresh_from(id, frame, ChangeCause::Other);
                        }
                        return Ok(());
                    }
                    let Ok((mark, cursor)) = batch.checked_mark() else {
                        if current {
                            self.deferred = None;
                            self.refresh_from(id, frame, ChangeCause::Other);
                        }
                        return Ok(());
                    };
                    let had_mark = frame
                        .editor()
                        .is_some_and(|e| !e.display().marked.is_empty());
                    let value = batch.commit.as_deref().unwrap_or("");
                    let changed = if let Some(range) = byte_range {
                        match frame.commit_surrounding(node, value, range) {
                            Ok(changed) => changed,
                            Err(_) => {
                                if current {
                                    self.deferred = None;
                                    self.refresh_from(id, frame, ChangeCause::Other);
                                }
                                return Ok(());
                            }
                        }
                    } else {
                        !value.is_empty() && frame.commit(value)
                    };
                    #[cfg(feature = "shell-fixtures")]
                    if changed {
                        self.report(id, frame);
                    }
                    if had_mark || !mark.is_empty() {
                        frame.preedit(mark, cursor.map(|range| (range.start, range.end)));
                    }
                    #[cfg(feature = "shell-fixtures")]
                    if self.trace_fixture
                        && let Some(editor) = frame.editor()
                        && (had_mark || !editor.display().marked.is_empty())
                    {
                        println!(
                            "Wayland mark {}: {:?}",
                            [TITLE, PEER_TITLE][id],
                            editor.display().marked
                        );
                    }
                    if current {
                        let other = self.deferred.take().is_some_and(|(_, external)| external);
                        self.refresh_from(
                            id,
                            frame,
                            if other && !changed {
                                ChangeCause::Other
                            } else {
                                ChangeCause::InputMethod
                            },
                        );
                    } else if (changed || had_mark || !mark.is_empty())
                        && let Some(editor) = frame.editor()
                    {
                        // Some compositors send an extra empty done at the old
                        // serial. A no-op does not create pending protocol state.
                        let external =
                            self.deferred.is_some_and(|(_, external)| external) && !changed;
                        self.deferred = Some((editor.revision(), external));
                    }
                }
            }
        }
        Ok(())
    }
    pub fn keyboard(&mut self, id: usize, frame: &mut NativeWidgetFrame, key: Key) -> Result<bool> {
        if self.entered != Some(id) || self.focused.is_none() || frame.text_node() != self.focused {
            return Ok(false);
        }
        if let Key::Command(chord) = key
            && Some(chord) == Shortcut::new('z', false)
        {
            if frame.edit(Edit::Undo)? {
                #[cfg(feature = "shell-fixtures")]
                self.report(id, frame);
                self.refresh(id, frame);
            }
            return Ok(true);
        }
        if key == Key::Escape && frame.cancel_preedit() {
            self.disable();
            self.refresh(id, frame);
            return Ok(true);
        }
        Ok(false)
    }
    #[cfg(feature = "shell-fixtures")]
    fn report(&self, id: usize, frame: &NativeWidgetFrame) {
        if self.trace_fixture
            && let Some(editor) = frame.editor()
        {
            println!(
                "Wayland IME {}: {:?}",
                [TITLE, PEER_TITLE][id],
                editor.text()
            );
        }
    }
}
impl Drop for WidgetNative {
    fn drop(&mut self) {
        self.input.destroy();
    }
}

#[cfg(test)]
mod tests;
