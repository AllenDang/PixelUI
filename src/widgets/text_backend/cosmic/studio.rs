//! Retro captions: shape the whole paragraph first, then substitute exact native
//! bitmap advances before wrapping and BiDi placement. No script is laid out by
//! Unicode scalar or otherwise broken into individually shaped characters.

use std::{
    collections::{HashMap, VecDeque},
    hash::{DefaultHasher, Hash, Hasher},
};

use cosmic_text::{
    Attrs, AttrsList, BidiParagraphs, Ellipsize, EllipsizeHeightLimit, FontSystem, Hinting,
    LayoutLine, ShapeBuffer, ShapeLine, Shaping, Weight, Wrap,
};
use unicode_segmentation::UnicodeSegmentation;

use super::{FontEngine, GlyphPaint, alignment, rgba};
use crate::{
    raster::Canvas,
    scene::{PointPx, RectPx, Rgba},
    widgets::{LabelLayout, LabelOverflow, bitmap::StudioType},
};

#[derive(Clone, Copy, PartialEq)]
struct Spec {
    native: StudioType,
    font: f32,
    width: u32,
    layout: LabelLayout,
}

impl Spec {
    fn new(area: RectPx, native: StudioType, layout: LabelLayout) -> Self {
        // Match the bitmap face optically, leaving room for taller marks.
        let em = (native.baseline() + native.dot()) as f32;
        Self {
            native,
            font: em.min((area.top.abs_diff(area.bottom) as f32 / 1.16).max(1.)),
            width: area.left.abs_diff(area.right),
            layout,
        }
    }

    fn key(self, text: &str) -> u64 {
        let mut hash = DefaultHasher::new();
        (
            text,
            self.native,
            self.font.to_bits(),
            self.width,
            self.layout.align as u8,
            self.layout.overflow as u8,
        )
            .hash(&mut hash);
        hash.finish()
    }

    fn shape(self, fonts: &mut FontSystem, text: &str) -> Vec<LayoutLine> {
        let attrs = AttrsList::new(&Attrs::new().weight(Weight::MEDIUM));
        let wrap = match self.layout.overflow {
            LabelOverflow::Wrap => Wrap::WordOrGlyph,
            _ => Wrap::None,
        };
        let ellipsize = match self.layout.overflow {
            LabelOverflow::Ellipsis => Ellipsize::End(EllipsizeHeightLimit::Lines(1)),
            _ => Ellipsize::None,
        };
        let mut scratch = ShapeBuffer::default();
        let mut laid_out = Vec::new();
        let mut lines = Vec::new();
        for paragraph in BidiParagraphs::new(text) {
            let mut shaped = ShapeLine::new(fonts, paragraph, &attrs, Shaping::Advanced, 4);
            self.use_native_glyphs(paragraph, &mut shaped);
            shaped.layout_to_buffer(
                &mut scratch,
                self.font,
                Some(self.width as f32),
                wrap,
                ellipsize,
                Some(alignment(self.layout.align)),
                &mut laid_out,
                None,
                Hinting::Disabled,
            );
            lines.append(&mut laid_out);
            if self.layout.overflow == LabelOverflow::Ellipsis {
                break;
            }
        }
        lines
    }

    fn use_native_glyphs(self, paragraph: &str, shaped: &mut ShapeLine) {
        let boundaries: Vec<_> = paragraph
            .grapheme_indices(true)
            .map(|(i, _)| i)
            .chain([paragraph.len()])
            .collect();
        // Do not substitute punctuation inside an RTL run: it may be mirrored.
        // LTR Latin words and number runs in an RTL paragraph are still eligible.
        for span in shaped.spans.iter_mut().filter(|span| span.level.is_ltr()) {
            for word in &mut span.words {
                let mut glyphs = Vec::with_capacity(word.glyphs.len());
                for cluster in word
                    .glyphs
                    .chunk_by(|a, b| a.start == b.start && a.end == b.end)
                {
                    let first = &cluster[0];
                    let native = paragraph.get(first.start..first.end).filter(|source| {
                        !source.is_empty()
                            && boundaries.binary_search(&first.start).is_ok()
                            && boundaries.binary_search(&first.end).is_ok()
                            && source.chars().all(|ch| self.native.advance(ch).is_some())
                    });
                    let Some(native) = native else {
                        glyphs.extend_from_slice(cluster);
                        continue;
                    };
                    // A Latin ligature may cover several native characters. Use
                    // their original advances, not the system ligature's width.
                    for (offset, ch) in native.char_indices() {
                        let mut glyph = first.clone();
                        glyph.start = first.start + offset;
                        glyph.end = glyph.start + ch.len_utf8();
                        glyph.metadata = ch as usize; // Plain fallback glyphs use metadata zero.
                        glyph.x_advance =
                            self.native.advance(ch).expect("validated glyph") as f32 / self.font;
                        glyph.y_advance = 0.;
                        glyph.x_offset = 0.;
                        glyph.y_offset = 0.;
                        glyph.ascent = self.native.baseline() as f32 / self.font;
                        glyph.descent =
                            (self.native.height() - self.native.baseline()) as f32 / self.font;
                        glyphs.push(glyph);
                    }
                }
                word.glyphs = glyphs;
            }
        }
    }
}

const MAX_ENTRIES: usize = 192;
const MAX_BYTES: usize = 96;

struct Entry {
    spec: Spec,
    text: Box<str>,
    lines: Vec<LayoutLine>,
}

#[derive(Default)]
pub(super) struct LayoutCache {
    entries: HashMap<u64, Entry>,
    fifo: VecDeque<u64>,
}

impl LayoutCache {
    fn get(&mut self, fonts: &mut FontSystem, text: &str, spec: Spec) -> &[LayoutLine] {
        let key = spec.key(text);
        if !self
            .entries
            .get(&key)
            .is_some_and(|e| e.spec == spec && e.text.as_ref() == text)
        {
            if !self.entries.contains_key(&key) {
                if self.fifo.len() == MAX_ENTRIES {
                    self.entries
                        .remove(&self.fifo.pop_front().expect("full caption cache"));
                }
                self.fifo.push_back(key);
            }
            self.entries.insert(
                key,
                Entry {
                    spec,
                    text: text.into(),
                    lines: spec.shape(fonts, text),
                },
            );
        }
        &self.entries[&key].lines
    }
}

impl FontEngine {
    pub(in crate::widgets) fn draw_studio_caption(
        &mut self,
        canvas: &mut Canvas<'_>,
        text: &str,
        area: RectPx,
        clip: RectPx,
        (ink, native): (Rgba, StudioType),
        layout: LabelLayout,
    ) {
        let Some(clip) = area.intersect(clip) else {
            return;
        };
        let spec = Spec::new(area, native, layout);
        let uncached;
        let lines = if text.len() <= MAX_BYTES && layout.overflow != LabelOverflow::Wrap {
            self.studio_labels.get(&mut self.fonts, text, spec)
        } else {
            uncached = spec.shape(&mut self.fonts, text);
            &uncached
        };
        let mut paint = GlyphPaint {
            canvas,
            fonts: &mut self.fonts,
            cache: &mut self.cache,
            origin: PointPx { x: area.left, y: 0 },
            clip,
        };
        let mut top = area.top;
        let row_height = native.height().max((spec.font * 1.30).ceil() as i32);
        let single = lines.len() == 1 && layout.overflow != LabelOverflow::Wrap;
        for line in lines {
            if top >= clip.bottom {
                break;
            }
            let bottom = if single {
                area.bottom
            } else {
                top.saturating_add(row_height).min(area.bottom)
            };
            let available = bottom.saturating_sub(top);
            // Match the existing English-only vertical placement pixel for pixel.
            let native_top = top.saturating_add((available - native.height()).max(0) / 2);
            let wanted_baseline = native_top.saturating_add(native.baseline());
            let min = top.saturating_add(line.max_ascent.ceil() as i32);
            let max = bottom.saturating_sub(line.max_descent.ceil() as i32);
            let baseline = if min <= max {
                wanted_baseline.clamp(min, max)
            } else {
                wanted_baseline
            };
            for glyph in &line.glyphs {
                if let Some(ch) = (glyph.metadata != 0)
                    .then(|| char::from_u32(glyph.metadata as u32))
                    .flatten()
                {
                    native.paint_glyph(
                        paint.canvas,
                        ch,
                        area.left.saturating_add(glyph.x.round() as i32),
                        native_top,
                        clip,
                        ink,
                    );
                } else {
                    paint.glyph_with_contrast(
                        glyph.physical((0., baseline as f32), 1.),
                        rgba(ink),
                        ink.alpha,
                        true,
                    );
                }
            }
            top = top.saturating_add(row_height);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_substitution_preserves_foreign_clusters_and_bidi_number_order() {
        let mut fonts = FontSystem::new();
        let native = StudioType::new(1.5, false);
        let area = RectPx {
            left: 0,
            top: 0,
            right: 480,
            bottom: 28,
        };
        let spec = Spec::new(area, native, LabelLayout::default());
        let text = "العَرَبِيَّة · हिन्दी · 👩🏽‍💻 · e\u{301} · office 06";
        let attrs = AttrsList::new(&Attrs::new().weight(Weight::MEDIUM));
        let mut shape = ShapeLine::new(&mut fonts, text, &attrs, Shaping::Advanced, 4);
        assert!(shape.rtl);
        let foreign = |line: &ShapeLine| {
            line.spans
                .iter()
                .flat_map(|span| &span.words)
                .flat_map(|word| &word.glyphs)
                .filter(|g| {
                    text.get(g.start..g.end)
                        .is_some_and(|s| s.chars().any(|ch| native.advance(ch).is_none()))
                })
                .map(|g| {
                    assert_eq!(g.metadata, 0, "a foreign cluster must stay shaped");
                    (
                        g.font_id,
                        g.glyph_id,
                        g.start,
                        g.end,
                        g.x_advance,
                        g.x_offset,
                        g.y_offset,
                    )
                })
                .collect::<Vec<_>>()
        };
        let reference = foreign(&shape);
        assert!(!reference.is_empty());
        spec.use_native_glyphs(text, &mut shape);
        assert_eq!(foreign(&shape), reference);
        let lines = spec.shape(&mut fonts, text);
        let mut ascii: Vec<_> = lines[0]
            .glyphs
            .iter()
            .filter(|g| g.metadata != 0 && g.start >= text.find("office").unwrap())
            .collect();
        ascii.sort_by(|a, b| a.x.total_cmp(&b.x));
        assert_eq!(
            ascii
                .iter()
                .map(|g| char::from_u32(g.metadata as u32).unwrap())
                .collect::<String>(),
            "office 06"
        );
        for glyph in ascii {
            let ch = char::from_u32(glyph.metadata as u32).unwrap();
            assert!((glyph.w - native.advance(ch).unwrap() as f32).abs() < 0.001);
        }
    }

    #[test]
    fn wrapping_reserves_native_width_before_laying_out_the_foreign_suffix() {
        let mut fonts = FontSystem::new();
        let native = StudioType::new(1.5, false);
        let right = 3 * native.advance('W').unwrap();
        let area = RectPx {
            left: 0,
            top: 0,
            right,
            bottom: 56,
        };
        let spec = Spec::new(
            area,
            native,
            LabelLayout {
                overflow: LabelOverflow::Wrap,
                ..LabelLayout::default()
            },
        );
        let lines = spec.shape(&mut fonts, "WWW 中");
        assert_eq!(lines.len(), 2);
        assert_eq!(
            lines[0]
                .glyphs
                .iter()
                .filter(|g| g.metadata == 'W' as usize)
                .count(),
            3
        );
        assert!(
            lines[1]
                .glyphs
                .iter()
                .any(|g| g.metadata == 0 && g.start == 4)
        );
    }
}
