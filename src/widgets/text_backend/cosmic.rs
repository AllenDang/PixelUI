//! Private CPU text boundary. A backend owns fonts, shaping and glyph caches;
//! callers retain the document, mask projection, interaction and scroll state.

use cosmic_text::{
    Align, Attrs, BidiParagraphs, BorrowedWithFontSystem, Buffer, Color, Ellipsize, FontSystem,
    Metrics, PhysicalGlyph, Shaping, SwashCache, SwashContent, Wrap,
};

use crate::widgets::{LabelAlign, LabelLayout};
use crate::{
    raster::{Canvas, ExtentPx, glyphs::GlyphPixels},
    scene::{PointPx, RectPx, Rgba},
};

#[path = "cosmic/labels.rs"]
mod labels;
#[path = "cosmic/pixel.rs"]
mod pixel;
#[path = "cosmic/studio.rs"]
mod studio;

pub(in crate::widgets) struct FontEngine {
    pub(in crate::widgets) fonts: FontSystem,
    pub(in crate::widgets) label: Buffer,
    cache: SwashCache,
    pixel_cache: pixel::GlyphCache,
    label_cache: labels::LayoutCache,
    studio_labels: studio::LayoutCache,
}

impl FontEngine {
    pub(in crate::widgets) fn new() -> Self {
        // The same system font database serves shaped labels and editable text.
        let mut fonts = FontSystem::new();
        let label = Buffer::new(&mut fonts, Metrics::new(16., 20.));
        Self {
            fonts,
            label,
            cache: SwashCache::new(),
            pixel_cache: pixel::GlyphCache::default(),
            label_cache: labels::LayoutCache::default(),
            studio_labels: studio::LayoutCache::default(),
        }
    }

    #[cfg(target_os = "macos")]
    pub(in crate::widgets) fn trim_raster_cache(&mut self) {
        self.cache = SwashCache::new();
        // The hard-edged cache is already bounded; keep it warm between redraws.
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
        style: (f32, Rgba, bool, f64),
        layout: LabelLayout,
    ) {
        let (size, ink, pixel_text, scale) = style;
        // Never reduce an international or mixed-script line to a 1-bit mask.
        // Keep the whole shaped run, including its marks and colored glyphs.
        let dot = (pixel_text && text.is_ascii()).then(|| pixel::dot(scale));
        let spec = labels::Spec::new(size, area, layout);
        if pixel_text && let Some(buffer) = self.label_cache.get(&mut self.fonts, text, spec) {
            let paint = GlyphPaint {
                canvas,
                fonts: &mut self.fonts,
                cache: &mut self.cache,
                origin: PointPx {
                    x: area.left,
                    y: area.top.saturating_add(spec.offset_y(area)),
                },
                clip,
            };
            paint.buffer(buffer, &mut self.pixel_cache, (ink, false, dot));
            return;
        }
        self.draw_shaped_label(
            canvas,
            text,
            area,
            clip,
            (size, ink, Attrs::new(), dot),
            layout,
        );
    }

    pub(in crate::widgets) fn shaped_label_width(&mut self, text: &str, size: f32) -> f32 {
        let attrs = Attrs::new();
        let font = size.clamp(1., 512.);
        let mut buffer = self.label.borrow_with(&mut self.fonts);
        buffer.set_metrics_and_size(Metrics::new(font, font * 1.22), None, None);
        buffer.set_wrap(Wrap::None);
        buffer.set_ellipsize(Ellipsize::None);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(false);
        buffer
            .layout_runs()
            .map(|row| row.line_w)
            .fold(0., f32::max)
    }

    pub(in crate::widgets) fn draw_shaped_label(
        &mut self,
        canvas: &mut Canvas<'_>,
        text: &str,
        area: RectPx,
        clip: RectPx,
        (size, ink, attrs, dot): (f32, Rgba, Attrs<'_>, Option<i32>),
        layout: LabelLayout,
    ) {
        let spec = labels::Spec::new(size, area, layout);
        spec.shape(&mut self.label, &mut self.fonts, text, &attrs);
        self.paint_label_buffer(
            canvas,
            PointPx {
                x: area.left,
                y: area.top.saturating_add(spec.offset_y(area)),
            },
            clip,
            (ink, false, dot),
        );
    }

    pub(in crate::widgets) fn draw_rich_text<'a>(
        &mut self,
        canvas: &mut Canvas<'_>,
        text: &str,
        spans: impl Iterator<Item = (&'a str, Attrs<'static>)> + Clone,
        area: RectPx,
        clip: RectPx,
        (size, ink, align): (f32, Rgba, LabelAlign),
    ) {
        let Some(clip) = area.intersect(clip) else {
            return;
        };
        let mut buffer = self.label.borrow_with(&mut self.fonts);
        let font = size.clamp(1., 512.);
        buffer.set_metrics_and_size(
            Metrics::new(font, font * 1.22),
            Some(area.right.abs_diff(area.left) as f32),
            Some(area.bottom.abs_diff(area.top) as f32),
        );
        buffer.set_wrap(Wrap::WordOrGlyph);
        buffer.set_ellipsize(Ellipsize::None);
        set_rich_text(&mut buffer, text, spans, rgba(ink), alignment(align));
        self.paint_label_buffer(
            canvas,
            PointPx {
                x: area.left,
                y: area.top,
            },
            clip,
            // Keep the fractional coverage and spacing of small styled glyphs.
            (ink, true, None),
        );
    }

    fn paint_label_buffer(
        &mut self,
        canvas: &mut Canvas<'_>,
        origin: PointPx,
        clip: RectPx,
        style: (Rgba, bool, Option<i32>),
    ) {
        self.label.shape_until_scroll(&mut self.fonts, false);
        GlyphPaint {
            canvas,
            fonts: &mut self.fonts,
            cache: &mut self.cache,
            origin,
            clip,
        }
        .buffer(&self.label, &mut self.pixel_cache, style);
    }
}

impl GlyphPaint<'_, '_> {
    fn buffer(
        mut self,
        buffer: &Buffer,
        pixel_cache: &mut pixel::GlyphCache,
        (ink, respect_ink_alpha, dot): (Rgba, bool, Option<i32>),
    ) {
        let color = rgba(ink);
        for run in buffer.layout_runs() {
            for glyph in run.glyphs {
                let color = glyph.color_opt.unwrap_or(color);
                let opacity = if respect_ink_alpha { color.a() } else { 255 };
                if let Some(dot) = dot {
                    self.pixel_glyph(pixel_cache, glyph, run.line_y, dot, color, opacity);
                } else {
                    self.glyph(glyph.physical((0., run.line_y), 1.), color, opacity);
                }
            }
        }
    }
}

fn set_rich_text<'a>(
    buffer: &mut BorrowedWithFontSystem<'_, Buffer>,
    text: &str,
    spans: impl Iterator<Item = (&'a str, Attrs<'static>)> + Clone,
    ink: Color,
    align: Align,
) {
    let defaults = Attrs::new();
    buffer.set_rich_text(spans.clone(), &defaults, Shaping::Advanced, Some(align));
    let boundaries: Vec<_> = spans
        .clone()
        .zip(spans.clone().skip(1))
        .scan(0, |end, ((left, attrs), (right, next_attrs))| {
            *end += left.len();
            let changes_ink = attrs.color_opt.unwrap_or(ink) != next_attrs.color_opt.unwrap_or(ink);
            Some(
                (changes_ink
                    && left.as_bytes().last().is_some_and(u8::is_ascii_graphic)
                    && right.as_bytes().first().is_some_and(u8::is_ascii_graphic))
                .then_some(*end),
            )
        })
        .flatten()
        .collect();
    if boundaries.is_empty() {
        return;
    }

    // Find paint boundaries inside an actual ASCII ligature, not between
    // ordinary glyphs. Leave non-ASCII clusters intact: their joining forms
    // or graphemes can depend on the surrounding characters.
    let mut breaks = Vec::new();
    for (line, paragraph) in BidiParagraphs::new(text).enumerate() {
        let start = paragraph.as_ptr() as usize - text.as_ptr() as usize;
        let first = boundaries.partition_point(|&boundary| boundary <= start);
        if boundaries
            .get(first)
            .is_none_or(|&boundary| boundary >= start + paragraph.len())
        {
            continue;
        }
        let Some(shape) = buffer.line_shape(line) else {
            continue;
        };
        for glyph in shape
            .spans
            .iter()
            .flat_map(|span| &span.words)
            .flat_map(|word| &word.glyphs)
        {
            let first = boundaries.partition_point(|&boundary| boundary <= start + glyph.start);
            let end = boundaries.partition_point(|&boundary| boundary < start + glyph.end);
            if first < end
                && paragraph[glyph.start..glyph.end]
                    .bytes()
                    .all(|b| b.is_ascii_graphic())
            {
                breaks.extend_from_slice(&boundaries[first..end]);
            }
        }
    }
    if breaks.is_empty() {
        return;
    }

    breaks.sort_unstable();
    let mut end = 0;
    let spans = spans.flat_map(|(text, attrs)| {
        end += text.len();
        // ZWNJ prevents this ligature without changing the retained text.
        let separator = breaks
            .binary_search(&end)
            .is_ok()
            .then(|| ("\u{200c}", attrs.clone()));
        std::iter::once((text, attrs)).chain(separator)
    });
    buffer.set_rich_text(spans, &defaults, Shaping::Advanced, Some(align));
}

fn alignment(align: LabelAlign) -> Align {
    match align {
        LabelAlign::Left => Align::Left,
        LabelAlign::Center => Align::Center,
        LabelAlign::Right => Align::Right,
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
    fn glyph(&mut self, physical: PhysicalGlyph, color: Color, opacity: u8) {
        self.glyph_with_contrast(physical, color, opacity, false);
    }

    fn glyph_with_contrast(
        &mut self,
        physical: PhysicalGlyph,
        color: Color,
        opacity: u8,
        studio: bool,
    ) {
        if opacity == 0 {
            return;
        }
        let Some(image) = self.cache.get_image(self.fonts, physical.cache_key) else {
            return;
        };
        let pixels = match image.content {
            SwashContent::Mask if studio => GlyphPixels::StudioCoverage {
                samples: &image.data,
                color: from_color(color),
            },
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
            .composite_glyph(origin, extent, pixels, self.clip, opacity);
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

#[path = "cosmic/editing.rs"]
mod editing;
pub(in crate::widgets) use editing::EditorText;

#[cfg(test)]
#[path = "cosmic/tests.rs"]
mod tests;
