//! Width-adaptive virtual grid. Layout, hit testing and accessibility share cell geometry.

use super::{
    RowKey, ScrollAxis, ScrollPort, ScrollSizePx, TextPainter, Theme, WidgetError, WidgetMessage,
    pixel,
    scroll::{clipped_tracks, virtual_band_rect},
};
use crate::{
    input::{Input, Key, Phase, PointerButton},
    layout::LogicalSize,
    node_map::NumericIndex,
    raster::{Canvas, ExtentPx},
    scene::{NodeId, PointPx, RectPx, Rgba},
};

#[cfg(feature = "text-widgets")]
use {
    super::Image,
    std::{collections::BTreeMap, sync::Arc},
};

#[cfg(feature = "text-widgets")]
struct AssetMarks {
    thumbnails: BTreeMap<RowKey, Arc<Image>>,
    glyphs: BTreeMap<RowKey, Arc<str>>,
    marks: Vec<RowKey>,
    #[cfg(feature = "accessibility")]
    multiple: bool,
}

mod updates;

#[derive(Debug, PartialEq, Eq)]
pub struct GridItem {
    pub key: RowKey,
    pub label: String,
    pub swatch: Option<Rgba>,
}

pub struct VirtualGrid {
    items: Vec<GridItem>,
    tile: LogicalSize,
    gap: u16,
    scroll: ScrollPort,
    selected: Option<usize>,
    #[cfg(feature = "text-widgets")]
    asset: Option<AssetMarks>,
    #[cfg(feature = "accessibility")]
    ax_ids: Option<Box<super::virtual_ids::VirtualIds>>,
}

impl VirtualGrid {
    pub fn new(tile: LogicalSize, gap: u16, items: Vec<GridItem>) -> Result<Self, WidgetError> {
        if !(1..=8192).contains(&tile.width)
            || !(1..=8192).contains(&tile.height)
            || items.len() > u32::MAX as usize
        {
            return Err(WidgetError::InvalidGrid);
        }
        updates::check_items(&items)?;
        Ok(Self {
            items,
            tile,
            gap,
            scroll: ScrollPort::default(),
            selected: None,
            #[cfg(feature = "text-widgets")]
            asset: None,
            #[cfg(feature = "accessibility")]
            ax_ids: None,
        })
    }

    pub fn items(&self) -> &[GridItem] {
        &self.items
    }

    pub fn selected(&self) -> Option<RowKey> {
        self.selected.map(|index| self.items[index].key)
    }

    #[cfg(feature = "text-widgets")]
    pub(super) fn set_asset_marks(
        &mut self,
        thumbnails: BTreeMap<RowKey, Arc<Image>>,
        marks: Vec<RowKey>,
        multiple: bool,
    ) {
        #[cfg(not(feature = "accessibility"))]
        let _ = multiple;
        self.asset = Some(AssetMarks {
            thumbnails,
            glyphs: BTreeMap::new(),
            marks,
            #[cfg(feature = "accessibility")]
            multiple,
        });
    }

    #[cfg(feature = "text-widgets")]
    pub(super) fn set_symbol_glyphs(&mut self, glyphs: BTreeMap<RowKey, Arc<str>>) {
        if let Some(asset) = &mut self.asset {
            asset.glyphs = glyphs;
        }
    }

    pub(super) fn is_chosen(&self, key: RowKey) -> bool {
        #[cfg(feature = "text-widgets")]
        if let Some(asset) = &self.asset {
            return asset.marks.binary_search(&key).is_ok();
        }
        self.selected() == Some(key)
    }

    #[cfg(feature = "text-widgets")]
    pub(super) fn asset_activation(&self, node: NodeId) -> Option<WidgetMessage> {
        self.asset.as_ref()?;
        Some(WidgetMessage::GridSelected {
            node,
            key: self.selected()?,
        })
    }

    #[cfg(feature = "accessibility")]
    pub(super) fn ax_state(&self, node: &mut accesskit::Node, geometry: GridGeometry) {
        node.set_row_count(geometry.rows);
        node.set_column_count(geometry.columns);
        #[cfg(feature = "text-widgets")]
        if self.asset.as_ref().is_some_and(|asset| asset.multiple) {
            node.set_multiselectable();
        }
        self.scroll.ax_vertical(node, geometry.size);
    }

    #[cfg(feature = "accessibility")]
    pub(super) fn ax_scroll(
        &mut self,
        bounds: RectPx,
        scale: f64,
        action: accesskit::Action,
        page: bool,
    ) -> bool {
        let g = self.geometry(bounds, scale);
        self.scroll
            .ax_scroll_vertical(g.size, g.y_pitch, action, page)
    }

    pub(super) fn geometry(&self, bounds: RectPx, scale: f64) -> GridGeometry {
        let to_px = |value| ((f64::from(value) * scale).round() as u32).min(i32::MAX as u32);
        let span = bounds.right.abs_diff(bounds.left);
        let width = to_px(self.tile.width).max(1).min(span);
        let height = to_px(self.tile.height).max(1);
        let gap = to_px(u32::from(self.gap));
        let x_pitch = width.saturating_add(gap).max(1);
        let y_pitch = height.saturating_add(gap);
        let columns = ((u64::from(span) + u64::from(gap)) / u64::from(x_pitch)).max(1) as usize;
        let rows = self.items.len().div_ceil(columns);
        let size = ScrollSizePx {
            viewport: ExtentPx {
                width: span,
                height: bounds.bottom.abs_diff(bounds.top),
            },
            content_width: u64::from(span),
            content_height: (rows as u64)
                .saturating_mul(u64::from(y_pitch))
                .saturating_sub(u64::from(gap)),
        };
        GridGeometry {
            bounds,
            size,
            columns,
            rows,
            x_pitch,
            y_pitch,
            width,
            height,
        }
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
        scope_scale: f64,
        input: Input,
        hit: Option<PointPx>,
    ) -> (bool, Option<WidgetMessage>) {
        let geometry = self.geometry(bounds, scope_scale);
        let index = match input {
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Pressed,
            } => {
                let offset = self.scroll.offset(geometry.size).y;
                hit.and_then(|point| geometry.index_at(point, offset))
            }
            Input::Key {
                key,
                phase: Phase::Pressed,
            } => match key {
                #[cfg(feature = "text-widgets")]
                Key::Enter | Key::Space if self.asset.is_some() && !self.items.is_empty() => {
                    Some(self.selected.unwrap_or(0))
                }
                Key::Left | Key::Right | Key::Up | Key::Down if !self.items.is_empty() => Some(
                    self.selected
                        .map_or(0, |old| match key {
                            Key::Left => old.saturating_sub(1),
                            Key::Right => old.saturating_add(1),
                            Key::Up => old.saturating_sub(geometry.columns),
                            Key::Down => old.saturating_add(geometry.columns),
                            _ => old,
                        })
                        .min(self.items.len() - 1),
                ),
                _ => None,
            },
            _ => None,
        };
        let (changed, message) =
            index.map_or((false, None), |index| self.select(node, geometry, index));
        #[cfg(feature = "text-widgets")]
        if index.is_some()
            && matches!(
                input,
                Input::PointerButton {
                    phase: Phase::Pressed,
                    ..
                } | Input::Key {
                    key: Key::Enter | Key::Space,
                    phase: Phase::Pressed
                }
            )
        {
            return (changed, message.or_else(|| self.asset_activation(node)));
        }
        (changed, message)
    }

    pub(super) fn select(
        &mut self,
        node: NodeId,
        geometry: GridGeometry,
        index: usize,
    ) -> (bool, Option<WidgetMessage>) {
        let Some(item) = self.items.get(index) else {
            return (false, None);
        };
        let row = (index / geometry.columns) as u64;
        let start = row.saturating_mul(u64::from(geometry.y_pitch));
        let scrolled = self.scroll.reveal(
            ScrollAxis::Vertical,
            geometry.size,
            start..start.saturating_add(u64::from(geometry.height)),
        );
        if self.selected.replace(index) != Some(index) {
            (
                true,
                Some(WidgetMessage::GridSelected {
                    node,
                    key: item.key,
                }),
            )
        } else {
            (scrolled, None)
        }
    }

    pub(super) fn cells(
        &self,
        geometry: GridGeometry,
        clip: RectPx,
    ) -> impl Iterator<Item = (usize, &GridItem, RectPx)> {
        let offset = self.scroll.offset(geometry.size).y;
        let visible = geometry.bounds.intersect(clip).unwrap_or(RectPx {
            right: geometry.bounds.left,
            bottom: geometry.bounds.top,
            ..geometry.bounds
        });
        let rows = clipped_tracks(
            geometry.bounds.top,
            visible.top..visible.bottom,
            offset,
            geometry.y_pitch,
        );
        let cols = clipped_tracks(
            geometry.bounds.left,
            visible.left..visible.right,
            0,
            geometry.x_pitch,
        );
        let rows = rows.start as usize..rows.end.min(geometry.rows as u64) as usize;
        let first_col = cols.start as usize;
        let end_col = cols.end.min(geometry.columns as u64) as usize;
        rows.flat_map(move |row| {
            (first_col..end_col).filter_map(move |col| {
                let index = row * geometry.columns + col;
                let cell = geometry.cell(index, offset);
                let item = self.items.get(index)?;
                cell.intersect(clip).map(|_| (index, item, cell))
            })
        })
    }

    pub(super) fn paint(
        &self,
        canvas: &mut Canvas<'_>,
        bounds: RectPx,
        clip: RectPx,
        scale: f64,
        style: (Theme, Option<&super::Metadata<RowKey, super::IconStyle>>),
        text: &mut TextPainter,
    ) {
        let (theme, icons) = style;
        pixel::fill(canvas, bounds, clip, pixel::tone(theme.surface, -15));
        let geometry = self.geometry(bounds, scale);
        let grid = pixel::unit(scale);
        let font = f32::from(theme.font_size) * scale as f32;
        for (_index, item, cell) in self.cells(geometry, clip) {
            let selected = self.is_chosen(item.key);
            pixel::plate(
                canvas,
                cell,
                clip,
                if selected {
                    theme.pressed
                } else {
                    theme.surface
                },
                grid,
                selected,
            );
            #[cfg(feature = "text-widgets")]
            if self.asset.is_some() && self.selected == Some(_index) {
                pixel::focus(canvas, cell, clip, scale, theme.text);
            }
            let mut contents = pixel::inset(cell, 4 * grid);
            if let Some(color) = item.swatch {
                let bottom = contents
                    .bottom
                    .saturating_sub((font * 1.22).ceil() as i32)
                    .max(contents.top);
                let thumbnail = RectPx { bottom, ..contents };
                pixel::fill(canvas, thumbnail, clip, color);
                contents.top = bottom;
            }
            #[cfg(feature = "text-widgets")]
            if let Some(image) = self
                .asset
                .as_ref()
                .and_then(|asset| asset.thumbnails.get(&item.key))
            {
                let bottom = contents
                    .bottom
                    .saturating_sub((font * 1.22).ceil() as i32)
                    .max(contents.top);
                draw_image_fit(canvas, image, RectPx { bottom, ..contents }, clip);
                contents.top = bottom;
            }
            #[cfg(feature = "text-widgets")]
            if let Some(glyph) = self
                .asset
                .as_ref()
                .and_then(|asset| asset.glyphs.get(&item.key))
            {
                let bottom = contents
                    .bottom
                    .saturating_sub((font * 1.22).ceil() as i32)
                    .max(contents.top);
                text.line(
                    canvas,
                    glyph,
                    RectPx { bottom, ..contents },
                    clip,
                    (font * 1.85, theme.text, false, scale),
                );
                contents.top = bottom;
            }
            if let Some(icon) = icons.and_then(|icons| icons.get(&item.key)) {
                contents = icon.paint_label(
                    canvas,
                    contents,
                    clip,
                    scale,
                    (theme.text, true),
                    item.label.is_empty(),
                );
            }
            text.line(
                canvas,
                &item.label,
                contents,
                clip,
                (font, theme.text, theme.pixel_text, scale),
            );
        }
    }
}

#[cfg(feature = "text-widgets")]
pub(super) fn draw_image_fit(canvas: &mut Canvas<'_>, image: &Image, rect: RectPx, clip: RectPx) {
    let w = rect.right.abs_diff(rect.left);
    let h = rect.bottom.abs_diff(rect.top);
    if w == 0 || h == 0 {
        return;
    }
    let source = image.extent();
    let scale =
        (f64::from(w) / f64::from(source.width)).min(f64::from(h) / f64::from(source.height));
    let width = ((f64::from(source.width) * scale).floor().max(1.) as u32).min(w);
    let height = ((f64::from(source.height) * scale).floor().max(1.) as u32).min(h);
    let left = i64::from(rect.left) + i64::from((w - width) / 2);
    let top = i64::from(rect.top) + i64::from((h - height) / 2);
    let target = RectPx {
        left: pixel::edge(left),
        top: pixel::edge(top),
        right: pixel::edge(left + i64::from(width)),
        bottom: pixel::edge(top + i64::from(height)),
    };
    canvas.blit_nearest(&image.pixmap().expect("validated image"), target, clip);
}

#[derive(Clone, Copy)]
pub(super) struct GridGeometry {
    bounds: RectPx,
    size: ScrollSizePx,
    pub(super) columns: usize,
    pub(super) rows: usize,
    x_pitch: u32,
    y_pitch: u32,
    width: u32,
    height: u32,
}

impl GridGeometry {
    fn cell(self, index: usize, offset: u64) -> RectPx {
        let col = (index % self.columns) as i64;
        let row = (index / self.columns) as u64;
        let x = i64::from(self.bounds.left) + col * i64::from(self.x_pitch);
        let band = virtual_band_rect(self.bounds, row, self.y_pitch, self.height, offset);
        RectPx {
            left: pixel::edge(x),
            right: pixel::edge(x + i64::from(self.width)),
            ..band
        }
    }

    fn index_at(self, point: PointPx, offset: u64) -> Option<usize> {
        if !self.bounds.contains(point) {
            return None;
        }
        let x = point.x.abs_diff(self.bounds.left);
        let y = u64::from(point.y.abs_diff(self.bounds.top)).saturating_add(offset);
        let col = (x / self.x_pitch) as usize;
        let row = usize::try_from(y / u64::from(self.y_pitch)).ok()?;
        if col >= self.columns
            || row >= self.rows
            || x % self.x_pitch >= self.width
            || y % u64::from(self.y_pitch) >= u64::from(self.height)
        {
            return None;
        }
        row.checked_mul(self.columns)?.checked_add(col)
    }
}
