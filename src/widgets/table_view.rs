//! Retained table header and visible cells, backed by the same two-axis scroll model.

use super::{
    ColumnKey, RowKey, ScrollAxis, ScrollPort, ScrollSizePx, SortDirection, TableModel, TableSort,
    TextPainter, Theme, WidgetError, WidgetMessage, pixel,
    scroll::{ScrollGrab, ScrollTracks, clipped_tracks},
    table::MAX_COLUMNS,
};
use crate::{
    input::{Input, Key, Phase, PointerButton},
    raster::Canvas,
    scene::{NodeId, PointPx, RectPx},
};

mod updates;
pub use updates::TableUpdateError;
#[cfg(feature = "accessibility")]
pub(super) mod ax;

#[derive(Clone, Copy)]
enum HeaderPress {
    Sort(ColumnKey),
    Resize {
        column: ColumnKey,
        x: i32,
        width: u16,
    },
    Scroll(ScrollGrab),
}

pub(super) struct TablePointer {
    pub(super) point: Option<PointPx>,
    pub(super) captured: bool,
    pub(super) hit: bool,
    pub(super) focus_version: u64,
}

pub struct TableView {
    model: TableModel,
    row_height: u16,
    scroll: ScrollPort,
    cursor: Option<RowKey>,
    keyboard_header: Option<usize>,
    keyboard_sort: Option<(ColumnKey, u64)>,
    header_press: Option<HeaderPress>,
    stretch: Option<ColumnKey>,
}

impl TableView {
    pub fn new(model: TableModel, row_height: u16) -> Result<Self, WidgetError> {
        if !(1..=512).contains(&row_height) {
            return Err(WidgetError::InvalidTableGeometry);
        }
        Ok(Self {
            model,
            row_height,
            scroll: ScrollPort::default(),
            cursor: None,
            keyboard_header: None,
            keyboard_sort: None,
            header_press: None,
            stretch: None,
        })
    }

    pub const fn model(&self) -> &TableModel {
        &self.model
    }

    /// Give this column spare viewport width, up to its maximum, without
    /// changing the model. Directly resizing it switches it to a fixed width.
    /// Unknown keys are ignored by low-level layout; use
    /// [`Self::try_with_stretched_column`] or managed binding to diagnose them.
    pub fn with_stretched_column(mut self, column: ColumnKey) -> Self {
        self.stretch = Some(column);
        self
    }

    pub fn try_with_stretched_column(self, column: ColumnKey) -> Result<Self, super::TableError> {
        let view = self.with_stretched_column(column);
        view.validate_stretch()?;
        Ok(view)
    }

    pub(super) fn validate_stretch(&self) -> Result<(), super::TableError> {
        if let Some(column) = self.stretch
            && !self.model.columns().iter().any(|entry| entry.key == column)
        {
            return Err(super::TableError::UnknownColumn { column });
        }
        Ok(())
    }

    fn geometry(&self, bounds: RectPx, scale: f64) -> Geometry {
        let row = ((f64::from(self.row_height) * scale).round() as u32).clamp(1, i32::MAX as u32);
        let split = bounds.top.saturating_add(row as i32).min(bounds.bottom);
        let mut logical_width = 0u32;
        let width_at = |logical| (f64::from(logical) * scale).round() as u32;
        let source = self.model.columns();
        let mut edges = [0; MAX_COLUMNS + 1];
        for (physical, column) in edges[1..].iter_mut().zip(source) {
            logical_width += u32::from(column.width);
            *physical = width_at(logical_width);
        }
        let height = (self.model.row_count() as u64).saturating_mul(u64::from(row));
        let body = RectPx {
            top: split,
            ..bounds
        };
        let (tracks, edges) =
            if let Some(index) = source.iter().position(|c| Some(c.key) == self.stretch) {
                ScrollTracks::fit(body, scale, |viewport| {
                    let mut fitted = edges;
                    let width = edges[source.len()];
                    let room = viewport.width.saturating_sub(width);
                    let cap = width_at(u32::from(source[index].max_width))
                        .saturating_sub(edges[index + 1] - edges[index]);
                    let extra = room.min(cap);
                    for edge in &mut fitted[index + 1..=source.len()] {
                        *edge += extra;
                    }
                    Ok::<_, std::convert::Infallible>((fitted, [u64::from(width + extra), height]))
                })
                .unwrap()
            } else {
                (
                    ScrollTracks::new(body, u64::from(edges[source.len()]), height, scale),
                    edges,
                )
            };
        Geometry {
            header: RectPx {
                right: tracks.body.right,
                bottom: split,
                ..bounds
            },
            body: tracks.body,
            edges,
            column_count: source.len(),
            size: tracks.size,
            row,
            tracks,
        }
    }

    fn displayed_width(&self, g: &Geometry, index: usize, scale: f64) -> u16 {
        let col = &self.model.columns()[index];
        if self.stretch == Some(col.key) {
            ((f64::from(g.edges[index + 1] - g.edges[index]) / scale).round() as u16)
                .clamp(col.min_width, col.max_width)
        } else {
            col.width
        }
    }

    fn resize(&mut self, column: ColumnKey, from: u16, requested: u16) -> bool {
        let Some(col) = self.model.columns().iter().find(|c| c.key == column) else {
            return false;
        };
        let target = requested.clamp(col.min_width, col.max_width);
        if self.stretch == Some(column) {
            if from == target {
                return false;
            }
            self.stretch = None;
            let _ = self.model.resize_column(column, target);
            true
        } else {
            self.model.resize_column(column, target).unwrap_or(false)
        }
    }

    fn user_resize(
        &mut self,
        node: NodeId,
        column: ColumnKey,
        from: u16,
        requested: u16,
    ) -> (bool, Option<WidgetMessage>) {
        if !self.resize(column, from, requested) {
            return (false, None);
        }
        let width = self
            .model
            .columns()
            .iter()
            .find(|col| col.key == column)
            .expect("resized column")
            .width;
        (
            true,
            Some(WidgetMessage::TableColumnResized {
                node,
                column,
                width,
            }),
        )
    }

    pub(super) fn consume_wheel(
        &mut self,
        bounds: RectPx,
        scale: f64,
        delta: (i32, i32),
    ) -> (i32, i32) {
        self.scroll
            .consume_wheel(self.geometry(bounds, scale).size, delta)
    }

    pub(super) fn input(
        &mut self,
        node: NodeId,
        bounds: RectPx,
        scale: f64,
        input: Input,
        pointer: TablePointer,
    ) -> (bool, Option<WidgetMessage>) {
        let TablePointer {
            point: pointer,
            captured,
            hit,
            focus_version,
        } = pointer;
        let g = self.geometry(bounds, scale);
        if let Input::Key { key, phase } = input
            && (self.keyboard_header.is_some() || (key == Key::Enter && phase == Phase::Pressed))
        {
            return self.header_key(node, bounds, scale, &g, (key, phase, focus_version));
        }
        match input {
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Pressed,
            } if captured && hit => {
                self.keyboard_sort = None;
                self.header_press = None;
                if let Some(point) = pointer {
                    if let Some((grab, changed)) = g.tracks.press(&mut self.scroll, point) {
                        self.header_press = Some(HeaderPress::Scroll(grab));
                        return (changed, None);
                    }
                    if let Some((column, divider)) = self.header_at(&g, point, scale) {
                        if divider {
                            let index = self
                                .model
                                .columns()
                                .iter()
                                .position(|c| c.key == column)
                                .expect("hit a model column");
                            let width = self.displayed_width(&g, index, scale);
                            self.header_press = Some(HeaderPress::Resize {
                                column,
                                x: point.x,
                                width,
                            });
                        } else {
                            self.header_press = Some(HeaderPress::Sort(column));
                        }
                    } else if g.body.contains(point) {
                        let position = i64::from(point.y) - i64::from(g.body.top);
                        let index = (self.scroll.offset(g.size).y.saturating_add(position as u64)
                            / u64::from(g.row)) as usize;
                        return self.select(node, &g, index);
                    }
                }
                (false, None)
            }
            Input::PointerMoved { .. } if captured => {
                if let (Some(point), Some(HeaderPress::Scroll(grab))) = (pointer, self.header_press)
                {
                    return (g.tracks.drag(&mut self.scroll, point, grab), None);
                }
                if let (Some(point), Some(HeaderPress::Resize { column, x, width })) =
                    (pointer, self.header_press)
                {
                    let logical =
                        ((f64::from(point.x) - f64::from(x)) / scale).round() + f64::from(width);
                    return self.user_resize(node, column, width, logical as u16);
                }
                (false, None)
            }
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Released,
            } => {
                let press = self.header_press.take();
                if let Some(HeaderPress::Sort(column)) = press
                    && captured
                    && hit
                    && pointer.and_then(|p| self.header_at(&g, p, scale)) == Some((column, false))
                {
                    return self.sort_column(node, &g, column);
                }
                (false, None)
            }
            Input::Key {
                key: key @ (Key::Up | Key::Down),
                phase: Phase::Pressed,
            } if self.model.row_count() > 0 => {
                let last = self.model.row_count() - 1;
                let down = key == Key::Down;
                let index = self
                    .cursor
                    .and_then(|key| self.model.display_index(key))
                    .map_or(if down { 0 } else { last }, |i| {
                        if down {
                            i.saturating_add(1).min(last)
                        } else {
                            i.saturating_sub(1)
                        }
                    });
                self.select(node, &g, index)
            }
            Input::Key {
                key: key @ (Key::Left | Key::Right),
                phase: Phase::Pressed,
            } => {
                let step = (24. * scale).round() as i64;
                (
                    self.scroll
                        .scroll(g.size, if key == Key::Left { -step } else { step }, 0),
                    None,
                )
            }
            _ => (false, None),
        }
    }

    fn header_key(
        &mut self,
        node: NodeId,
        bounds: RectPx,
        scale: f64,
        g: &Geometry,
        event: (Key, Phase, u64),
    ) -> (bool, Option<WidgetMessage>) {
        let (key, phase, focus_version) = event;
        let Some(index) = self.keyboard_header else {
            let index = self
                .model
                .sort()
                .and_then(|sort| {
                    self.model
                        .columns()
                        .iter()
                        .position(|col| col.key == sort.column)
                })
                .unwrap_or(0);
            self.focus_header(g, index);
            return (true, None);
        };
        let column = &self.model.columns()[index];
        match (key, phase) {
            (Key::Space, Phase::Pressed) => {
                self.keyboard_sort = Some((column.key, focus_version));
                (false, None)
            }
            (Key::Space, Phase::Released)
                if self.keyboard_sort.take() == Some((column.key, focus_version)) =>
            {
                self.sort_column(node, g, column.key)
            }
            (Key::Left | Key::Right, Phase::Pressed) => {
                let next = if key == Key::Left {
                    index.saturating_sub(1)
                } else {
                    (index + 1).min(g.column_count - 1)
                };
                self.focus_header(g, next);
                (true, None)
            }
            (Key::ZoomIn | Key::ZoomOut, Phase::Pressed) => {
                let from = self.displayed_width(g, index, scale);
                let width = if key == Key::ZoomIn {
                    from.saturating_add(8)
                } else {
                    from.saturating_sub(8)
                };
                let result = self.user_resize(node, column.key, from, width);
                if result.0 {
                    self.focus_header(&self.geometry(bounds, scale), index);
                }
                result
            }
            (Key::Down, Phase::Pressed) => {
                self.keyboard_sort = None;
                self.keyboard_header = None;
                (true, None)
            }
            _ => (false, None),
        }
    }

    fn focus_header(&mut self, g: &Geometry, index: usize) {
        if self.keyboard_header != Some(index) {
            self.keyboard_sort = None;
        }
        let span = u64::from(g.edges[index])..u64::from(g.edges[index + 1]);
        self.scroll.reveal(ScrollAxis::Horizontal, g.size, span);
        self.keyboard_header = Some(index);
    }

    fn sort_column(
        &mut self,
        node: NodeId,
        geometry: &Geometry,
        column: ColumnKey,
    ) -> (bool, Option<WidgetMessage>) {
        let direction = if self.model.sort()
            == Some(TableSort {
                column,
                direction: SortDirection::Ascending,
            }) {
            SortDirection::Descending
        } else {
            SortDirection::Ascending
        };
        let sort = TableSort { column, direction };
        if !self.model.set_sort(Some(sort)).unwrap_or(false) {
            return (false, None);
        }
        if let Some(index) = self.cursor.and_then(|key| self.model.display_index(key)) {
            self.reveal(geometry, index);
        }
        (true, Some(WidgetMessage::TableSorted { node, sort }))
    }

    fn header_at(
        &self,
        geometry: &Geometry,
        point: PointPx,
        scale: f64,
    ) -> Option<(ColumnKey, bool)> {
        if !geometry.header.contains(point) {
            return None;
        }
        let x =
            u64::from(point.x.abs_diff(geometry.header.left)) + self.scroll.offset(geometry.size).x;
        let adjust = (scale * 4.).round().max(1.) as u64;
        self.model
            .columns()
            .iter()
            .zip(geometry.bands())
            .find_map(|(column, [left, right])| {
                let left = u64::from(left);
                let right = u64::from(right);
                (left <= x && x < right).then_some((
                    column.key,
                    right.saturating_sub(x) <= adjust.min((right - left) / 3),
                ))
            })
    }

    fn select(
        &mut self,
        node: NodeId,
        g: &Geometry,
        index: usize,
    ) -> (bool, Option<WidgetMessage>) {
        let Some((source, row)) = self.model.entry_at(index) else {
            return (false, None);
        };
        let key = row.key;
        let revealed = self.reveal(g, index);
        self.keyboard_sort = None;
        let also_left_header = self.keyboard_header.take().is_some();
        if self.cursor == Some(key) {
            return (revealed || also_left_header, None);
        }
        self.model.select_only(source);
        self.cursor = Some(key);
        (true, Some(WidgetMessage::TableSelected { node, row: key }))
    }

    fn reveal(&mut self, g: &Geometry, index: usize) -> bool {
        let start = (index as u64).saturating_mul(u64::from(g.row));
        self.scroll.reveal(
            ScrollAxis::Vertical,
            g.size,
            start..start.saturating_add(u64::from(g.row)),
        )
    }

    pub(super) fn paint(
        &self,
        canvas: &mut Canvas<'_>,
        bounds: RectPx,
        clip: RectPx,
        scale: f64,
        (theme, focused): (Theme, bool),
        text: &mut TextPainter,
    ) {
        let g = self.geometry(bounds, scale);
        let grid = pixel::unit(scale);
        let font = f32::from(theme.font_size) * scale as f32;
        let offset = self.scroll.offset(g.size);
        pixel::fill(canvas, g.body, clip, theme.surface);
        g.tracks.paint(&self.scroll, canvas, clip, scale, theme);
        if let Some(header_clip) = g.header.intersect(clip) {
            for (index, (column, [left, right])) in
                self.model.columns().iter().zip(g.bands()).enumerate()
            {
                let room = g.cell_rect(g.header, left, right, offset.x);
                if room.intersect(header_clip).is_none() {
                    continue;
                }
                pixel::plate(
                    canvas,
                    room,
                    header_clip,
                    pixel::tone(theme.surface, -20),
                    grid,
                    false,
                );
                let label = if let Some(sort) =
                    self.model.sort().filter(|sort| sort.column == column.key)
                {
                    std::borrow::Cow::Owned(format!(
                        "{} {}",
                        column.label,
                        if sort.direction == SortDirection::Ascending {
                            "^"
                        } else {
                            "v"
                        }
                    ))
                } else {
                    std::borrow::Cow::Borrowed(column.label.as_str())
                };
                let contents = RectPx {
                    left: room.left.saturating_add(4 * grid),
                    right: room.right.saturating_sub(grid),
                    ..room
                };
                text.line(
                    canvas,
                    &label,
                    contents,
                    header_clip,
                    (font, theme.text, theme.pixel_text, scale),
                );
                if focused && self.keyboard_header == Some(index) {
                    pixel::focus(canvas, room, header_clip, scale, theme.text);
                }
            }
        }
        if let Some(body_clip) = g.body.intersect(clip) {
            let visible =
                clipped_tracks(g.body.top, body_clip.top..body_clip.bottom, offset.y, g.row);
            let first = visible.start;
            for (i, (source, row)) in self.model.visible_entries(visible).enumerate() {
                let visual = first + i as u64;
                let band = g.row_rect(visual, offset.y);
                if band.intersect(body_clip).is_none() {
                    continue;
                }
                if self.model.is_source_selected(source) {
                    pixel::fill(canvas, band, body_clip, theme.pressed);
                } else if !visual.is_multiple_of(2) {
                    pixel::fill(canvas, band, body_clip, pixel::tone(theme.surface, -8));
                }
                for (value, [left, right]) in row.cells.iter().zip(g.bands()) {
                    let room = g.cell_rect(band, left, right, offset.x);
                    let contents = RectPx {
                        left: room.left.saturating_add(4 * grid),
                        right: room.right.saturating_sub(grid),
                        ..room
                    };
                    text.line(
                        canvas,
                        value,
                        contents,
                        body_clip,
                        (font, theme.text, theme.pixel_text, scale),
                    );
                }
            }
        }
    }
}

struct Geometry {
    header: RectPx,
    body: RectPx,
    edges: [u32; MAX_COLUMNS + 1],
    column_count: usize,
    size: ScrollSizePx,
    row: u32,
    tracks: ScrollTracks,
}

impl Geometry {
    fn bands(&self) -> impl ExactSizeIterator<Item = [u32; 2]> + '_ {
        self.edges[..=self.column_count].array_windows().copied()
    }

    fn row_rect(&self, visual: u64, offset: u64) -> RectPx {
        super::scroll::virtual_row_rect(self.body, visual, self.row, offset)
    }

    fn cell_rect(&self, band: RectPx, left: u32, right: u32, offset: u64) -> RectPx {
        let edge = |x| pixel::edge(i64::from(self.body.left) + i64::from(x) - offset as i64);
        RectPx {
            left: edge(left),
            right: edge(right),
            ..band
        }
    }
}

#[cfg(test)]
mod tests;
