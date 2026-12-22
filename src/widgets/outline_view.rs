//! Virtual outline rows, with the same state for pointer, keyboard, and accessibility.

use super::{
    OutlineAction, OutlineChange, OutlineModel, OutlineRow, ScrollAxis, ScrollPort, ScrollSizePx,
    TextPainter, Theme, WidgetError, WidgetMessage, pixel,
    scroll::{clipped_tracks, virtual_row_rect},
};
use crate::{
    input::{Input, Key, Phase, PointerButton},
    raster::{Canvas, ExtentPx},
    scene::{NodeId, PointPx, RectPx},
};

pub struct OutlineView {
    model: OutlineModel,
    row_height: u16,
    scroll: ScrollPort,
}

mod updates;
pub use updates::OutlineUpdateError;

impl OutlineView {
    #[cfg(feature = "accessibility")]
    pub(super) fn ax_scroll_state(&self, bounds: RectPx, scale: f64, node: &mut accesskit::Node) {
        self.scroll.ax_vertical(node, self.size(bounds, scale).1);
    }

    #[cfg(feature = "accessibility")]
    pub(super) fn ax_scroll(
        &mut self,
        bounds: RectPx,
        scale: f64,
        action: accesskit::Action,
        page: bool,
    ) -> bool {
        let (row, size) = self.size(bounds, scale);
        self.scroll.ax_scroll_vertical(size, row, action, page)
    }

    pub fn new(model: OutlineModel, row_height: u16) -> Result<Self, WidgetError> {
        if !(1..=512).contains(&row_height) {
            return Err(WidgetError::InvalidList);
        }
        Ok(Self {
            model,
            row_height,
            scroll: ScrollPort::default(),
        })
    }

    pub const fn model(&self) -> &OutlineModel {
        &self.model
    }

    fn size(&self, bounds: RectPx, scale: f64) -> (u32, ScrollSizePx) {
        let row = ((f64::from(self.row_height) * scale).round() as u32).clamp(1, i32::MAX as u32);
        let viewport = ExtentPx {
            width: bounds.right.abs_diff(bounds.left),
            height: bounds.bottom.abs_diff(bounds.top),
        };
        (
            row,
            ScrollSizePx {
                viewport,
                content_width: u64::from(viewport.width),
                content_height: (self.model.visible_count() as u64).saturating_mul(u64::from(row)),
            },
        )
    }

    pub(super) fn consume_wheel(
        &mut self,
        bounds: RectPx,
        scale: f64,
        delta: (i32, i32),
    ) -> (i32, i32) {
        self.scroll.consume_wheel(self.size(bounds, scale).1, delta)
    }

    pub(super) fn input(
        &mut self,
        node: NodeId,
        bounds: RectPx,
        scale: f64,
        event: Input,
        point: Option<PointPx>,
    ) -> (bool, Option<WidgetMessage>) {
        let (height, size) = self.size(bounds, scale);
        let action = match event {
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Pressed,
            } => point.and_then(|position| {
                if !bounds.contains(position) {
                    return None;
                }
                let offset = self.scroll.offset(size).y;
                let index = offset.saturating_add(u64::from(position.y.abs_diff(bounds.top)))
                    / u64::from(height);
                let row = self
                    .model
                    .visible_rows(index..index.saturating_add(1))
                    .next()?;
                let marker = marker_rect(bounds, row.depth, scale);
                if position.x >= marker.left
                    && position.x < marker.right
                    && let Some(expanded) = row.expanded
                {
                    Some(OutlineAction::SetExpanded {
                        key: row.key,
                        expanded: !expanded,
                    })
                } else {
                    Some(OutlineAction::Select(row.key))
                }
            }),
            Input::Key {
                key,
                phase: Phase::Pressed,
            } => self.key_action(key),
            _ => None,
        };
        action.map_or((false, None), |action| {
            self.apply(node, bounds, scale, action)
        })
    }

    fn key_action(&self, key: Key) -> Option<OutlineAction> {
        let count = self.model.visible_count();
        if count == 0 {
            return None;
        }
        let index = self
            .model
            .selected()
            .and_then(|row| self.model.visible_index(row));
        let target = |index: usize| {
            self.model
                .visible_rows(index as u64..index as u64 + 1)
                .next()
        };
        match key {
            Key::Up => Some(OutlineAction::Select(
                target(index.map_or(count - 1, |index| index.saturating_sub(1)))?.key,
            )),
            Key::Down => Some(OutlineAction::Select(
                target(index.map_or(0, |index| (index + 1).min(count - 1)))?.key,
            )),
            Key::Left | Key::Right => {
                let row = target(index?)?;
                match (key, row.expanded) {
                    (Key::Left, Some(true)) => Some(OutlineAction::SetExpanded {
                        key: row.key,
                        expanded: false,
                    }),
                    (Key::Right, Some(false)) => Some(OutlineAction::SetExpanded {
                        key: row.key,
                        expanded: true,
                    }),
                    (Key::Right, Some(true)) => {
                        Some(OutlineAction::Select(target(index? + 1)?.key))
                    }
                    (Key::Left, _) => self.model.parent(row.key).map(OutlineAction::Select),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    pub(super) fn apply(
        &mut self,
        node: NodeId,
        bounds: RectPx,
        scale: f64,
        action: OutlineAction,
    ) -> (bool, Option<WidgetMessage>) {
        let Ok(change) = self.model.apply(action) else {
            return (false, None);
        };
        if change == OutlineChange::Unchanged {
            return (false, None);
        }
        self.reveal_selection(bounds, scale);
        (true, Some(WidgetMessage::OutlineChanged { node, change }))
    }

    fn reveal_selection(&mut self, bounds: RectPx, scale: f64) {
        let (height, size) = self.size(bounds, scale);
        self.scroll.scroll(size, 0, 0);
        if let Some(index) = self
            .model
            .selected()
            .and_then(|row| self.model.visible_index(row))
        {
            let offset = (index as u64).saturating_mul(u64::from(height));
            self.scroll.reveal(
                ScrollAxis::Vertical,
                size,
                offset..offset.saturating_add(u64::from(height)),
            );
        }
    }

    pub(super) fn paint(
        &self,
        canvas: &mut Canvas<'_>,
        bounds: RectPx,
        clip: RectPx,
        scale: f64,
        style: (
            Theme,
            Option<&super::Metadata<super::RowKey, super::IconStyle>>,
        ),
        text: &mut TextPainter,
    ) {
        let (theme, icons) = style;
        pixel::fill(canvas, bounds, clip, theme.surface);
        let font = f32::from(theme.font_size) * scale as f32;
        let style = (font, theme.text, theme.pixel_text, scale);
        for (_, row, band) in self.rows(bounds, clip, scale) {
            if row.selected {
                pixel::fill(canvas, band, clip, theme.pressed);
            }
            let marker = marker_rect(band, row.depth, scale);
            if let Some(expanded) = row.expanded {
                text.line(
                    canvas,
                    if expanded { "v" } else { ">" },
                    marker,
                    clip,
                    style,
                );
            }
            let left = marker.right.saturating_add(3 * pixel::unit(scale));
            let area = RectPx { left, ..band };
            let area = icons
                .and_then(|icons| icons.get(&row.key))
                .map_or(area, |icon| {
                    icon.paint_label(
                        canvas,
                        area,
                        clip,
                        scale,
                        (theme.text, true),
                        row.label.is_empty(),
                    )
                });
            text.line(canvas, row.label, area, clip, style);
        }
    }

    pub(super) fn rows(
        &self,
        bounds: RectPx,
        clip: RectPx,
        scale: f64,
    ) -> impl Iterator<Item = (usize, OutlineRow<'_>, RectPx)> {
        let (height, size) = self.size(bounds, scale);
        let offset = self.scroll.offset(size).y;
        let visible = bounds.intersect(clip).map_or(0..0, |area| {
            clipped_tracks(bounds.top, area.top..area.bottom, offset, height)
        });
        let first = visible.start;
        self.model
            .visible_entries(visible)
            .enumerate()
            .filter_map(move |(i, (source, row))| {
                let rect = virtual_row_rect(bounds, first + i as u64, height, offset);
                rect.intersect(clip).map(|_| (source, row, rect))
            })
    }
}

fn marker_rect(bounds: RectPx, depth: u32, scale: f64) -> RectPx {
    let indent = (f64::from(depth) * 12. * scale).round() as u32;
    let limit = bounds.right.abs_diff(bounds.left) / 2;
    let left = bounds.left.saturating_add(indent.min(limit) as i32);
    let right = left
        .saturating_add((14. * scale).round().max(1.) as i32)
        .min(bounds.right);
    RectPx {
        left,
        right,
        ..bounds
    }
}
