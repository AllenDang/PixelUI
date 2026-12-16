//! One-bit icon masks. Their color belongs to the view, not the bitmap.

use super::{GroupKind, Widget, WidgetError, Widgets, pixel};
use crate::{
    raster::Canvas,
    scene::{NodeId, RectPx, Rgba, Scene},
};

mod catalog;
pub use catalog::BUILTIN_ICONS;

/// A 16×16 monochrome mask stored in exactly 32 bytes.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Icon([u16; 16]);

impl Icon {
    /// Rows run top to bottom. Bit 15 is the leftmost pixel; 1 means ink.
    pub const fn from_rows(rows: [u16; 16]) -> Self {
        Self(rows)
    }

    /// Center a 1–16 row by 1–16 column ASCII mask. `#` is ink; `.` and
    /// space are transparent. Ragged rows and any other characters are invalid.
    pub const fn from_pattern(pattern: &[&str]) -> Option<Self> {
        if pattern.is_empty() || pattern.len() > 16 {
            return None;
        }
        let width = pattern[0].len();
        if width == 0 || width > 16 {
            return None;
        }
        let mut rows = [0; 16];
        let top = (16 - pattern.len()) / 2;
        let left = (16 - width) / 2;
        let mut y = 0;
        while y < pattern.len() {
            let line = pattern[y].as_bytes();
            if line.len() != width {
                return None;
            }
            let mut x = 0;
            while x < width {
                match line[x] {
                    b'#' => rows[top + y] |= 1 << (15 - left - x),
                    b'.' | b' ' => {}
                    _ => return None,
                }
                x += 1;
            }
            y += 1;
        }
        Some(Self(rows))
    }

    pub fn named(name: &str) -> Option<Self> {
        let index = BUILTIN_ICONS
            .binary_search_by(|(entry, _)| entry.cmp(&name))
            .ok()?;
        Some(BUILTIN_ICONS[index].1)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct IconStyle {
    pub icon: Icon,
    /// Side of the square in logical pixels. Must be positive.
    pub side: u16,
    /// `None` inherits the component's ink. Disabled controls use muted ink.
    pub tint: Option<Rgba>,
}

impl Widgets {
    /// Add or clear an icon on a labeled widget, control, or text field.
    /// Size the host yourself; this does not change the measured layout or AX name.
    pub fn set_icon(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        icon: Option<IconStyle>,
    ) -> Result<(), WidgetError> {
        if !scene.contains_node(node) {
            return Err(WidgetError::UnknownNode { node });
        }
        if icon.is_some_and(|style| style.side == 0) {
            return Err(WidgetError::InvalidImage);
        }
        match self.by_node.get_mut(&node) {
            #[cfg(feature = "text-widgets")]
            Some(Widget::TextField(field)) => {
                if field.icon() != icon {
                    field.set_icon(icon);
                    scene.invalidate_content(node);
                }
                return Ok(());
            }
            Some(Widget::Group {
                kind: GroupKind::Form | GroupKind::Section,
                ..
            }) => {}
            Some(
                Widget::Label { .. }
                | Widget::Tooltip { .. }
                | Widget::Control { .. }
                | Widget::CommandItem { .. }
                | Widget::Status { .. }
                | Widget::Spinner { .. }
                | Widget::Progress { .. }
                | Widget::Swatch { .. },
            ) => {}
            _ => return Err(WidgetError::IncompatibleProperty { node }),
        }
        if self.icons.get(&node).copied() != icon {
            if let Some(icon) = icon {
                self.icons.insert(node, icon);
            } else {
                self.icons.remove(&node);
            }
            scene.invalidate_content(node);
        }
        Ok(())
    }

    /// Style a keyed row in a list, outline, grid, Select, or ComboBox. The icon
    /// follows its key through refresh and filtering. Pass `None` to forget it.
    pub fn set_item_icon(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        key: super::RowKey,
        icon: Option<IconStyle>,
    ) -> Result<(), WidgetError> {
        if !scene.contains_node(node) {
            return Err(WidgetError::UnknownNode { node });
        }
        if icon.is_some_and(|style| style.side == 0) {
            return Err(WidgetError::InvalidImage);
        }
        #[cfg(feature = "text-widgets")]
        let node = self
            .selects
            .get(&node)
            .map(|select| select.list)
            .or_else(|| self.combos.get(&node).map(|combo| combo.list))
            .unwrap_or(node);
        if !scene.contains_node(node) {
            return Err(WidgetError::UnknownNode { node });
        }
        match self.by_node.get(&node) {
            Some(Widget::List(list)) if list.is_keyed() => {}
            Some(Widget::Outline(_) | Widget::VirtualGrid(_)) => {}
            _ => return Err(WidgetError::IncompatibleProperty { node }),
        }
        if self
            .item_icons
            .get(&node)
            .and_then(|icons| icons.get(&key))
            .copied()
            != icon
        {
            if let Some(icon) = icon {
                self.item_icons
                    .get_or_insert_default(node)
                    .insert(key, icon);
            } else if let Some(icons) = self.item_icons.get_mut(&node) {
                icons.remove(&key);
                if icons.is_empty() {
                    self.item_icons.remove(&node);
                }
            }
            scene.invalidate_content(node);
        }
        Ok(())
    }

    pub(super) fn forget_icons(&mut self, node: NodeId) {
        self.icons.remove(&node);
        self.item_icons.remove(&node);
    }
}

impl IconStyle {
    /// A mask is centered for an icon-only label; otherwise it reserves leading
    /// space and leaves room for text. Run the same placement for IME/hit testing.
    pub(super) fn place(
        self,
        area: RectPx,
        scale: f64,
        centered: bool,
    ) -> Option<(RectPx, RectPx)> {
        area.intersect(area)?;
        let width = i64::from(area.right) - i64::from(area.left);
        let height = i64::from(area.bottom) - i64::from(area.top);
        let gap = (4. * scale).round().max(1.) as i64;
        let side = i64::from((f64::from(self.side) * scale).round().max(1.) as i32)
            .min(height)
            .min(if centered {
                width
            } else {
                (width - gap - 1).min(width / 2)
            });
        if side <= 0 {
            return None;
        }
        let top = i64::from(area.top) + (height - side) / 2;
        let left = i64::from(area.left) + if centered { (width - side) / 2 } else { 0 };
        let rect = RectPx {
            left: left as i32,
            top: top as i32,
            right: (left + side) as i32,
            bottom: (top + side) as i32,
        };
        Some((
            rect,
            if centered {
                area
            } else {
                RectPx {
                    left: (left + side + gap) as i32,
                    ..area
                }
            },
        ))
    }

    pub(super) fn paint(
        self,
        canvas: &mut Canvas<'_>,
        rect: RectPx,
        clip: RectPx,
        fallback: Rgba,
        enabled: bool,
    ) {
        let ink = if enabled {
            self.tint.unwrap_or(fallback)
        } else {
            fallback
        };
        let Some(clip) = rect.intersect(clip) else {
            return;
        };
        let side = i64::from(rect.right) - i64::from(rect.left);
        // Nearest neighbor at each destination pixel's center, expressed as
        // source-run edges so scaling does not multiply the number of draws.
        let edge = |origin: i32, index: u16| {
            (i64::from(origin) + (i64::from(index) * side + 7) / 16) as i32
        };
        for (y, &row) in self.icon.0.iter().enumerate() {
            if row == 0 {
                continue;
            }
            let top = edge(rect.top, y as u16);
            let bottom = edge(rect.top, y as u16 + 1);
            if top >= bottom || top >= clip.bottom || bottom <= clip.top {
                continue;
            }
            let mut row = row;
            while row != 0 {
                let left = row.leading_zeros() as u16;
                let count = (row << left).leading_ones() as u16;
                let right = left + count;
                pixel::fill(
                    canvas,
                    RectPx {
                        left: edge(rect.left, left),
                        right: edge(rect.left, right),
                        top,
                        bottom,
                    },
                    clip,
                    ink,
                );
                row &= u16::MAX.checked_shr(u32::from(right)).unwrap_or(0);
            }
        }
    }

    pub(super) fn paint_label(
        self,
        canvas: &mut Canvas<'_>,
        area: RectPx,
        clip: RectPx,
        scale: f64,
        appearance: (Rgba, bool),
        icon_only: bool,
    ) -> RectPx {
        if let Some((rect, text)) = self.place(area, scale, icon_only) {
            self.paint(canvas, rect, clip, appearance.0, appearance.1);
            text
        } else {
            area
        }
    }
}

#[cfg(test)]
mod tests;
