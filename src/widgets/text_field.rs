//! Retained editor state and shared geometry for paint, hit testing and native anchoring.

use unicode_segmentation::UnicodeSegmentation;

use super::text_backend::{EditorInk, EditorText, FontEngine};
use super::{Theme, Widget, WidgetError, Widgets, pixel};
use crate::{
    raster::Canvas,
    scene::{NodeId, PointPx, RectPx, Scene},
    text::{ByteRange, Edit, ImeSession, Selection, TextEditor, TextError, TextMode, TextOptions},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum FieldPurpose {
    Text,
    Password,
    Search,
}

pub struct TextField {
    editor: TextEditor,
    purpose: FieldPurpose,
    pub(crate) suggestions: Option<NodeId>,
    session: Option<ImeSession>,
    #[cfg(all(target_os = "macos", feature = "macos-native-shell-experiment"))]
    appkit_replacement: Option<ByteRange>,
    scroll: (i32, i32),
    follow: bool,
}

impl TextField {
    pub fn new(options: TextOptions, value: String) -> Result<Self, TextError> {
        Ok(Self {
            editor: TextEditor::new(options, value)?,
            purpose: FieldPurpose::Text,
            suggestions: None,
            session: None,
            #[cfg(all(target_os = "macos", feature = "macos-native-shell-experiment"))]
            appkit_replacement: None,
            scroll: (0, 0),
            follow: true,
        })
    }

    /// A single-line password. The caller can explicitly read the retained value,
    /// but text shaping, accessibility and clipboard export never receive it.
    /// Not a memory-zeroization or operating-system secure-input guarantee.
    pub fn password(max_bytes: usize, value: String) -> Result<Self, TextError> {
        let mut field = Self::new(
            TextOptions {
                max_document_bytes: max_bytes,
                max_preedit_bytes: max_bytes.min(TextOptions::default().max_preedit_bytes),
                undo_entries: 0,
                undo_bytes: 0,
                allow_context: false,
                ..TextOptions::default()
            },
            value,
        )?;
        field.purpose = FieldPurpose::Password;
        Ok(field)
    }

    pub(crate) fn is_password(&self) -> bool {
        self.purpose == FieldPurpose::Password
    }

    /// A bounded single-line query. Enter submits; Escape clears a non-empty query.
    pub fn search(max_bytes: usize, value: String) -> Result<Self, TextError> {
        let mut field = Self::new(
            TextOptions {
                max_document_bytes: max_bytes,
                ..TextOptions::default()
            },
            value,
        )?;
        field.purpose = FieldPurpose::Search;
        Ok(field)
    }

    pub(crate) fn is_search(&self) -> bool {
        self.purpose == FieldPurpose::Search
    }

    pub fn editor(&self) -> &TextEditor {
        &self.editor
    }

    pub(crate) fn apply(&mut self, edit: Edit<'_>) -> Result<bool, TextError> {
        let changed = self.editor.apply(edit)?;
        self.follow = true;
        Ok(changed)
    }

    pub(crate) fn preedit(&mut self, mark: &str, selection: Option<(usize, usize)>) {
        if mark.is_empty() {
            self.cancel();
            return;
        }
        let Some(session) = self.session() else {
            return;
        };
        let selection = selection
            .filter(|&(start, end)| {
                start <= end && mark.is_char_boundary(start) && mark.is_char_boundary(end)
            })
            .map(|(start, end)| ByteRange { start, end });
        if self.editor.preedit(session, mark, selection, None).is_err() {
            // Keep the native transaction active but do not display an invalid update.
            let _ = self.editor.preedit(session, "", None, None);
        }
        self.follow = true;
    }

    pub(crate) fn commit(&mut self, value: &str) {
        if let Some(session) = self.session() {
            let _ = self.editor.commit_ime(session, value, None);
        }
        self.cancel();
        self.follow = true;
    }

    #[cfg(all(target_os = "linux", feature = "linux-native-shell-experiment"))]
    pub(crate) fn commit_versioned(
        &mut self,
        value: &str,
        range: crate::text::VersionedRange,
    ) -> Result<bool, TextError> {
        // Native surrounding edits are only allowed on context-enabled fields.
        if !self.editor.permits_surrounding() {
            return Err(TextError::ContextUnavailable);
        }
        if self.editor.revision() != range.revision {
            return Err(TextError::StaleRevision);
        }
        let had_session = self.composing();
        let session = self.session().ok_or(TextError::CounterExhausted)?;
        let changed = self.editor.commit_ime(session, value, Some(range));
        if changed.is_ok() || !had_session {
            self.cancel();
        }
        changed
    }

    pub(crate) fn composing(&self) -> bool {
        self.session.is_some()
    }

    pub(crate) fn cancel(&mut self) -> bool {
        #[cfg(all(target_os = "macos", feature = "macos-native-shell-experiment"))]
        {
            self.appkit_replacement = None;
        }
        if let Some(session) = self.session.take() {
            let _ = self.editor.cancel_ime(session);
            self.follow = true;
            true
        } else {
            false
        }
    }

    #[cfg(all(target_os = "macos", feature = "macos-native-shell-experiment"))]
    pub(crate) fn appkit_transaction<T>(
        &mut self,
        action: impl FnOnce(&mut crate::text::appkit::Borrowed<'_>) -> Result<T, TextError>,
    ) -> Result<T, TextError> {
        let mut client = crate::text::appkit::Borrowed {
            editor: &mut self.editor,
            session: &mut self.session,
            replacement: &mut self.appkit_replacement,
        };
        let result = action(&mut client)?;
        self.follow = true;
        Ok(result)
    }

    fn session(&mut self) -> Option<ImeSession> {
        if self.session.is_none() {
            self.session = self.editor.begin_ime().ok();
        }
        self.session
    }

    #[cfg(feature = "desktop-services")]
    pub(crate) fn clipboard<C: crate::text::TextClipboard>(
        &mut self,
        action: crate::text::ClipboardAction,
        clipboard: &mut C,
    ) -> Result<bool, crate::text::ClipboardError<C::Error>> {
        if self.is_password() && !matches!(action, crate::text::ClipboardAction::Paste) {
            return Ok(false);
        }
        let changed = self.editor.clipboard(action, clipboard)?;
        self.follow |= changed;
        Ok(changed)
    }
}

impl Widgets {
    /// Read the retained document, not its temporary preedit text.
    pub fn text_editor(&self, node: NodeId) -> Option<&TextEditor> {
        self.text_field(node).map(TextField::editor)
    }

    /// Apply an editor command and invalidate the associated retained node.
    pub fn edit_text(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        edit: Edit<'_>,
    ) -> Result<bool, WidgetError> {
        if scene.widget_bounds(node).is_none() {
            return Err(WidgetError::UnknownNode { node });
        }
        let changed = self
            .text_field_mut(node)
            .ok_or(WidgetError::NotTextField { node })?
            .apply(edit)
            .map_err(WidgetError::Text)?;
        scene.invalidate_content(node);
        Ok(changed)
    }

    /// Associates an ordinary, nonempty-when-shown list with a search field. The
    /// app owns its rows and visibility, and handles `ListActivated` to apply a row.
    /// Down focuses the visible list; Escape returns focus to the query and hides it.
    pub fn bind_search_suggestions(
        &mut self,
        scene: &Scene,
        field: NodeId,
        list: NodeId,
    ) -> Result<(), WidgetError> {
        for node in [field, list] {
            if scene.widget_bounds(node).is_none() {
                return Err(WidgetError::UnknownNode { node });
            }
        }
        if !self
            .text_field(field)
            .is_some_and(|search| search.is_search() && search.suggestions.is_none())
            || !matches!(self.by_node.get(&list), Some(Widget::List(view)) if view.search.is_none() && !view.is_multiple())
        {
            return Err(WidgetError::InvalidSearchSuggestions { field, list });
        }
        if let Some(Widget::List(view)) = self.by_node.get_mut(&list) {
            view.search = Some(field);
        }
        if let Some(search) = self.text_field_mut(field) {
            search.suggestions = Some(list);
        }
        Ok(())
    }

    pub(super) fn search_suggestion_key(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        key: crate::input::Key,
        scale: f64,
    ) -> bool {
        use crate::input::Key;
        match key {
            Key::Down => {
                if let Some(list) = self.text_field(node).and_then(|field| field.suggestions)
                    && let Some(Widget::List(view)) = self.by_node.get_mut(&list)
                    && let Some(row) = view.selected.or_else(|| view.next_item(false))
                    && let Some(bounds) = scene.widget_bounds(list)
                    && scene.set_focus(Some(list)).is_ok()
                {
                    let (height, content, viewport) = view.dimensions(bounds, scale);
                    let start = view.display_of(row).unwrap_or(0) as u64 * height;
                    view.selected = Some(row);
                    view.scroll.reveal(start, start + height, content, viewport);
                    scene.invalidate_content(list);
                    return true;
                }
            }
            Key::Escape => {
                if let Some(Widget::List(view)) = self.by_node.get(&node)
                    && let Some(search) = view.search
                    && scene.set_focus(Some(search)).is_ok()
                {
                    return scene.set_visible(node, false).is_ok();
                }
            }
            _ => {}
        }
        false
    }
    pub(crate) fn text_field(&self, node: NodeId) -> Option<&TextField> {
        match self.by_node.get(&node)? {
            Widget::TextField(field) => Some(field),
            _ => None,
        }
    }

    pub(crate) fn text_field_mut(&mut self, node: NodeId) -> Option<&mut TextField> {
        match self.by_node.get_mut(&node)? {
            Widget::TextField(field) => Some(field),
            _ => None,
        }
    }

    pub(crate) fn text_theme(&self) -> Theme {
        self.theme
    }
}

pub(super) struct EditorPainter {
    text: EditorText,
    scratch: String,
    mask_offsets: Vec<usize>,
}

#[derive(Clone, Copy)]
pub(crate) enum TextMotion {
    Up,
    Down,
    Home,
    End,
}

impl EditorPainter {
    pub(super) fn new(engine: &mut FontEngine) -> Self {
        Self {
            text: EditorText::new(engine),
            scratch: String::new(),
            mask_offsets: Vec::new(),
        }
    }

    pub(super) fn layout(
        &mut self,
        engine: &mut FontEngine,
        field: &TextField,
        bounds: RectPx,
        theme: Theme,
        scale: f64,
    ) -> Option<TextLayout<'_>> {
        let pad = ((f64::from(theme.padding) * scale).round() as i32).max(2);
        let mut area = pixel::inset(bounds, pad);
        area.intersect(bounds)?;
        let size = (f32::from(theme.font_size) * scale as f32).clamp(1., 512.);
        let height = (size * 1.3).ceil();
        let multi = field.editor.mode() == TextMode::MultiLine;
        if !multi {
            let extra = (area.bottom.saturating_sub(area.top) - height as i32).max(0) / 2;
            area.top += extra;
            area.bottom = area.bottom.min(area.top.saturating_add(height as i32));
        }
        let width = area.right.abs_diff(area.left) as f32;
        let display = field.editor.display();
        self.scratch.clear();
        self.mask_offsets.clear();
        let spans = [display.before, display.marked, display.after];
        if field.is_password() {
            // Only these synthetic ASCII glyphs ever reach the shaping or raster caches.
            let mut base = 0;
            for span in spans {
                for (offset, _) in span.grapheme_indices(true) {
                    self.mask_offsets.push(base + offset);
                    self.scratch.push('*');
                }
                base += span.len();
            }
            self.mask_offsets.push(base);
        } else {
            for span in spans {
                self.scratch.push_str(span);
            }
        }
        let projected = |byte| mask_byte(&self.mask_offsets, byte);
        let caret_byte = display.caret.map(projected);
        self.text.shape(
            engine,
            &mut self.scratch,
            size,
            height,
            multi.then_some((width - 1.).max(1.)),
        );
        let mut layout = TextLayout {
            text: &self.text,
            mask_offsets: &self.mask_offsets,
            area,
            offset: field.scroll,
            max: (0, 0),
            caret: None,
            candidate: None,
            selection: ByteRange {
                start: projected(display.selection.start),
                end: projected(display.selection.end),
            },
            mark: ByteRange {
                start: projected(display.before.len()),
                end: projected(display.before.len() + display.marked.len()),
            },
            font_size: size,
        };
        let content = self.text.extent();
        let height_px = area.bottom.saturating_sub(area.top);
        let width_px = width as i32;
        layout.max = if multi {
            (0, (content.1 as i32 - height_px).max(0))
        } else {
            (
                (content.0.ceil() as i32)
                    .saturating_add(1)
                    .saturating_sub(width_px)
                    .max(0),
                0,
            )
        };
        layout.offset = (
            layout.offset.0.clamp(0, layout.max.0),
            layout.offset.1.clamp(0, layout.max.1),
        );
        let position =
            caret_byte.or_else(|| (!display.marked.is_empty()).then_some(layout.mark.end));
        if let Some(caret) = position.and_then(|byte| layout.position(byte)) {
            if field.follow {
                layout.offset.0 = reveal(layout.offset.0, caret.left, caret.right, width_px)
                    .clamp(0, layout.max.0);
                layout.offset.1 = reveal(layout.offset.1, caret.top, caret.bottom, height_px)
                    .clamp(0, layout.max.1);
            }
            layout.candidate = Some(layout.place(caret));
            layout.caret = caret_byte.and(layout.candidate);
        }
        Some(layout)
    }
}

fn mask_byte(offsets: &[usize], byte: usize) -> usize {
    if offsets.is_empty() {
        byte
    } else {
        offsets
            .partition_point(|&offset| offset <= byte)
            .saturating_sub(1)
    }
}

fn reveal(offset: i32, start: i32, end: i32, length: i32) -> i32 {
    if start < offset || end.saturating_sub(start) > length {
        start
    } else {
        offset.max(end.saturating_sub(length))
    }
}

pub(super) struct TextLayout<'a> {
    text: &'a EditorText,
    mask_offsets: &'a [usize],
    area: RectPx,
    offset: (i32, i32),
    max: (i32, i32),
    caret: Option<RectPx>,
    candidate: Option<RectPx>,
    selection: ByteRange,
    mark: ByteRange,
    font_size: f32,
}

impl TextLayout<'_> {
    fn position(&self, byte: usize) -> Option<RectPx> {
        self.text.caret(byte)
    }

    fn place(&self, rect: RectPx) -> RectPx {
        let x = self.area.left.saturating_sub(self.offset.0);
        let y = self.area.top.saturating_sub(self.offset.1);
        RectPx {
            left: x.saturating_add(rect.left),
            right: x.saturating_add(rect.right),
            top: y.saturating_add(rect.top),
            bottom: y.saturating_add(rect.bottom),
        }
    }

    pub(super) fn anchor(&self, clip: RectPx) -> Option<RectPx> {
        self.candidate?.intersect(self.area)?.intersect(clip)
    }

    #[cfg(all(target_os = "macos", feature = "macos-native-shell-experiment"))]
    pub(super) fn first_fragment(
        &self,
        range: crate::text::Utf16Range,
        clip: RectPx,
    ) -> Option<(RectPx, crate::text::Utf16Range)> {
        let (area, actual) = self.text.first_fragment(range)?;
        let rect = self.place(area);
        let clip = self.area.intersect(clip)?;
        // Insertion points and newline-only ranges are zero-width rectangles.
        let visible = if rect.left == rect.right {
            let top = rect.top.max(clip.top);
            let bottom = rect.bottom.min(clip.bottom);
            (top < bottom && (clip.left..=clip.right).contains(&rect.left)).then_some(RectPx {
                top,
                bottom,
                ..rect
            })?
        } else {
            rect.intersect(clip)?
        };
        Some((visible, actual))
    }

    pub(super) fn offset(&self) -> (i32, i32) {
        self.offset
    }

    fn hit(&self, x: f32, y: f32) -> Option<usize> {
        let byte = self.text.hit(x, y)?;
        Some(self.mask_offsets.get(byte).copied().unwrap_or(byte))
    }

    pub(super) fn hit_point(&self, point: PointPx) -> Option<usize> {
        self.hit(
            ((i64::from(point.x) - i64::from(self.area.left)) + i64::from(self.offset.0)) as f32,
            ((i64::from(point.y) - i64::from(self.area.top)) + i64::from(self.offset.1)) as f32,
        )
    }

    pub(super) fn motion(&self, caret: usize, motion: TextMotion) -> Option<usize> {
        let rect = self.position(mask_byte(self.mask_offsets, caret))?;
        let y = rect.top as f32 + (rect.bottom - rect.top) as f32 / 2.;
        match motion {
            TextMotion::Up => self.hit(rect.left as f32, y - (rect.bottom - rect.top) as f32),
            TextMotion::Down => self.hit(rect.left as f32, y + (rect.bottom - rect.top) as f32),
            TextMotion::Home => self.hit(-1., y),
            TextMotion::End => self.hit(f32::MAX, y),
        }
    }

    pub(super) fn wheel(&self, x: i32, y: i32) -> super::paint::EditorWheel {
        let vertical_as_horizontal = x == 0 && self.max.1 == 0;
        let (left, top) = self.offset;
        let left_next = left
            .saturating_add(if vertical_as_horizontal { y } else { x })
            .clamp(0, self.max.0);
        let top_next = top.saturating_add(y).clamp(0, self.max.1);
        let dx = left_next - left;
        let dy = top_next - top;
        let remaining = if vertical_as_horizontal {
            (0, y - dx)
        } else {
            (x - dx, y - dy)
        };
        super::paint::EditorWheel {
            offset: (left_next, top_next),
            remaining,
        }
    }

    pub(super) fn paint(
        &self,
        canvas: &mut Canvas<'_>,
        clip: RectPx,
        theme: Theme,
        focused: bool,
        engine: &mut FontEngine,
    ) {
        let Some(clip) = self.area.intersect(clip) else {
            return;
        };
        let location = self.place(RectPx {
            left: 0,
            right: 0,
            top: 0,
            bottom: 0,
        });
        self.text.draw(
            canvas,
            engine,
            EditorInk {
                origin: PointPx {
                    x: location.left,
                    y: location.top,
                },
                viewport: self.area,
                clip,
                font_size: self.font_size,
                text: theme.text,
                selection: (focused && self.selection.start != self.selection.end)
                    .then_some((self.selection, pixel::tone(theme.accent, -90))),
                mark: (self.mark, theme.accent),
            },
        );
        if focused && let Some(caret) = self.caret.and_then(|caret| caret.intersect(clip)) {
            canvas.fill(caret, theme.accent);
        }
    }
}

impl TextField {
    pub(crate) fn select(&mut self, byte: usize, extend: bool) -> bool {
        let text = self.editor.text();
        let caret = text
            .grapheme_indices(true)
            .map(|(at, _)| at)
            .chain([text.len()])
            .min_by_key(|&at| at.abs_diff(byte))
            .unwrap_or(0);
        self.apply(Edit::Select(Selection {
            caret,
            anchor: if extend {
                self.editor.selection().anchor
            } else {
                caret
            },
        }))
        .unwrap_or(false)
    }

    pub(crate) fn scroll_to(&mut self, offset: (i32, i32)) {
        self.follow = false;
        self.scroll = offset;
    }

    pub(crate) fn remember_scroll(&mut self, offset: (i32, i32)) {
        self.scroll = offset;
    }
}

#[cfg(test)]
mod tests;
