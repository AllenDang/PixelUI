//! Private CPU text boundary. A backend owns fonts, shaping and glyph caches;
//! callers retain the document, mask projection, interaction and scroll state.

use cosmic_text::{
    Align, Attrs, Buffer, Color, Ellipsize, EllipsizeHeightLimit, FontSystem, Metrics,
    PhysicalGlyph, Shaping, SwashCache, SwashContent, Wrap,
};

use crate::widgets::{LabelAlign, LabelLayout, LabelOverflow};
use crate::{
    raster::{Canvas, ExtentPx, glyphs::GlyphPixels},
    scene::{PointPx, RectPx, Rgba},
};

pub(in crate::widgets) struct FontEngine {
    pub(in crate::widgets) fonts: FontSystem,
    pub(in crate::widgets) label: Buffer,
    cache: SwashCache,
}

impl FontEngine {
    pub(in crate::widgets) fn new() -> Self {
        #[cfg(feature = "pixel-font-zh-hans")]
        let mut fonts = crate::widgets::optional_font::font_system();
        #[cfg(not(feature = "pixel-font-zh-hans"))]
        let mut fonts = FontSystem::new();
        let label = Buffer::new(&mut fonts, Metrics::new(16., 20.));
        Self {
            fonts,
            label,
            cache: SwashCache::new(),
        }
    }

    #[cfg(target_os = "macos")]
    pub(in crate::widgets) fn trim_raster_cache(&mut self) {
        self.cache = SwashCache::new();
    }

    #[cfg(test)]
    pub(in crate::widgets) fn label_metrics(&self) -> (usize, f32) {
        self.label
            .layout_runs()
            .fold((0, 0.), |(n, width), run| (n + 1, width.max(run.line_w)))
    }

    pub(in crate::widgets) fn draw_label(
        &mut self,
        canvas: &mut Canvas<'_>,
        text: &str,
        area: RectPx,
        clip: RectPx,
        style: (f32, Rgba, bool),
        layout: LabelLayout,
    ) {
        let (size, ink, _pixel_text) = style;
        let attrs = Attrs::new();
        #[cfg(feature = "pixel-font-zh-hans")]
        let attrs = crate::widgets::optional_font::label_attrs(attrs, text, _pixel_text);
        self.draw_shaped_label(canvas, text, area, clip, (size, ink, attrs), layout);
    }

    pub(in crate::widgets) fn draw_shaped_label(
        &mut self,
        canvas: &mut Canvas<'_>,
        text: &str,
        area: RectPx,
        clip: RectPx,
        (size, ink, attrs): (f32, Rgba, Attrs<'_>),
        layout: LabelLayout,
    ) {
        let mut buffer = self.label.borrow_with(&mut self.fonts);
        let font = size.clamp(1., 512.);
        let line_height = font * 1.22;
        let wraps = layout.overflow == LabelOverflow::Wrap;
        let width =
            (layout != LabelLayout::default()).then_some(area.right.abs_diff(area.left) as f32);
        let available = area.bottom.abs_diff(area.top);
        buffer.set_metrics_and_size(
            Metrics::new(font, line_height),
            width,
            wraps.then_some(available as f32),
        );
        buffer.set_wrap(if wraps { Wrap::WordOrGlyph } else { Wrap::None });
        buffer.set_ellipsize(if layout.overflow == LabelOverflow::Ellipsis {
            Ellipsize::End(EllipsizeHeightLimit::Lines(1))
        } else {
            Ellipsize::None
        });
        let align = width.map(|_| match layout.align {
            LabelAlign::Left => Align::Left,
            LabelAlign::Center => Align::Center,
            LabelAlign::Right => Align::Right,
        });
        buffer.set_text(text, &attrs, Shaping::Advanced, align);
        let offset_y = if wraps {
            0
        } else {
            (available.saturating_sub(line_height.ceil() as u32) / 2) as i32
        };
        self.label.shape_until_scroll(&mut self.fonts, false);
        let mut paint = GlyphPaint {
            canvas,
            fonts: &mut self.fonts,
            cache: &mut self.cache,
            origin: PointPx {
                x: area.left,
                y: area.top.saturating_add(offset_y),
            },
            clip,
        };
        let color = rgba(ink);
        // Retained labels are plain text. The only alternate Attrs changes
        // the font family; neither path attaches run colors or decorations.
        for run in self.label.layout_runs() {
            for glyph in run.glyphs {
                paint.glyph(glyph.physical((0., run.line_y), 1.), color);
            }
        }
    }
}

struct GlyphPaint<'a, 'p> {
    canvas: &'a mut Canvas<'p>,
    fonts: &'a mut FontSystem,
    cache: &'a mut SwashCache,
    origin: PointPx,
    clip: RectPx,
}

impl GlyphPaint<'_, '_> {
    // Share cache lookup and clipped compositing between labels and editable text.
    fn glyph(&mut self, physical: PhysicalGlyph, color: Color) {
        let Some(image) = self.cache.get_image(self.fonts, physical.cache_key) else {
            return;
        };
        let pixels = match image.content {
            SwashContent::Mask => GlyphPixels::Coverage {
                samples: &image.data,
                color: from_color(color),
            },
            SwashContent::Color => GlyphPixels::StraightRgba(&image.data),
            SwashContent::SubpixelMask => {
                // Keep the pinned upstream handling of unsupported subpixel images.
                self.cache
                    .with_pixels(self.fonts, physical.cache_key, color, |_, _, _| {});
                return;
            }
        };
        let placement = image.placement;
        let origin = PointPx {
            x: self
                .origin
                .x
                .saturating_add(physical.x)
                .saturating_add(placement.left),
            y: self
                .origin
                .y
                .saturating_add(physical.y)
                .saturating_sub(placement.top),
        };
        let extent = ExtentPx {
            width: placement.width,
            height: placement.height,
        };
        self.canvas
            .composite_glyph(origin, extent, pixels, self.clip);
    }
}

fn rgba(ink: Rgba) -> Color {
    Color::rgba(ink.red, ink.green, ink.blue, ink.alpha)
}

fn from_color(color: Color) -> Rgba {
    Rgba {
        red: color.r(),
        green: color.g(),
        blue: color.b(),
        alpha: color.a(),
    }
}

#[cfg(feature = "text-widgets")]
#[path = "cosmic/editing.rs"]
mod editing;
#[cfg(feature = "text-widgets")]
pub(in crate::widgets) use editing::EditorText;

#[cfg(test)]
#[path = "cosmic/tests.rs"]
mod tests;
