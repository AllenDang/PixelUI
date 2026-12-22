use super::*;
use crate::raster::{Canvas, ExtentPx, Pixel};
use crate::scene::RectPx;
use crate::widgets::LabelLayout;
use cosmic_text::{CacheKeyFlags, fontdb};

const SPECIMEN: &str = "Open 中文 · 日本語 · 한글 · السَّلَام";
const INK: Rgba = Rgba {
    red: 240,
    green: 220,
    blue: 185,
    alpha: 255,
};

#[test]
fn fallback_preserves_shaping_clipping_and_reuses_masks_across_scales() {
    let mut engine = super::super::FontEngine::new();
    let ink = Pixel::from_straight(INK);
    let mut masks_at_1x = 0;
    for scale in [1., 2., 1.25] {
        let width = if scale == 2. { 416 } else { 208 };
        let height = if scale == 2. { 42 } else { 21 };
        let area = RectPx {
            left: 0,
            top: 0,
            right: width,
            bottom: height,
        };
        let damage = RectPx {
            left: 3,
            top: 7,
            right: width - 9,
            bottom: height - 4,
        };
        let draw = |engine: &mut super::super::FontEngine, pixel, clip, ink| {
            let extent = ExtentPx {
                width: width as u32,
                height: height as u32,
            };
            let mut pixels = vec![Pixel::TRANSPARENT; (width * height) as usize];
            engine.draw_label(
                &mut Canvas::new(&mut pixels, extent, width as usize).unwrap(),
                SPECIMEN,
                area,
                clip,
                (12. * scale as f32, ink, pixel, scale),
                LabelLayout::default(),
            );
            pixels
        };
        let shaped = |buffer: &cosmic_text::Buffer| {
            buffer
                .layout_runs()
                .flat_map(|run| run.glyphs)
                .map(|g| (g.font_id, g.glyph_id, g.start, g.end, g.x, g.w, g.level))
                .collect::<Vec<_>>()
        };
        draw(&mut engine, false, area, INK);
        let smooth_shaping = shaped(&engine.label);
        let full = draw(&mut engine, true, area, INK);
        assert_eq!(shaped(engine.label_cache.last().unwrap()), smooth_shaping);
        assert!(full.contains(&ink));
        assert!(full.iter().all(|&px| px == ink || px == Pixel::TRANSPARENT));
        let misses = engine.pixel_cache.misses;
        assert!(misses > 0);
        if scale == 1. {
            masks_at_1x = misses;
        } else if scale == 2. {
            assert_eq!(
                misses, masks_at_1x,
                "integer DPI should share the 12px masks"
            );
            for block in full.chunks_exact(2 * width as usize) {
                for x in (0..width as usize).step_by(2) {
                    assert_eq!(
                        [
                            block[x + 1],
                            block[x + width as usize],
                            block[x + width as usize + 1]
                        ],
                        [block[x]; 3]
                    );
                }
            }
        }
        let tint = Rgba { red: 99, ..INK };
        let partial = draw(&mut engine, true, damage, tint);
        assert_eq!(
            engine.pixel_cache.misses, misses,
            "damage and tint must not rasterize again"
        );
        for (i, &px) in full.iter().enumerate() {
            let x = i as i32 % width;
            let y = i as i32 / width;
            assert_eq!(
                partial[i],
                if px == ink && damage.contains(PointPx { x, y }) {
                    Pixel::from_straight(tint)
                } else {
                    Pixel::TRANSPARENT
                }
            );
        }
    }
}

#[test]
fn system_color_emoji_keeps_its_original_pixels() {
    let mut engine = super::super::FontEngine::new();
    let area = RectPx {
        left: 0,
        top: 0,
        right: 56,
        bottom: 36,
    };
    let extent = ExtentPx {
        width: 56,
        height: 36,
    };
    let mut draw = |pixel| {
        let mut pixels = vec![Pixel::TRANSPARENT; 56 * 36];
        engine.draw_label(
            &mut Canvas::new(&mut pixels, extent, 56).unwrap(),
            "😀",
            area,
            area,
            (24., INK, pixel, 2.),
            LabelLayout::default(),
        );
        pixels
    };
    let smooth = draw(false);
    let has_color = smooth.iter().any(|p| {
        let [r, g, b, a] = p.rgba();
        a == 255 && [r, g, b] != [INK.red, INK.green, INK.blue]
    });
    if has_color {
        assert_eq!(draw(true), smooth);
    }
}

#[test]
fn glyph_cache_evicts_for_byte_and_entry_budgets() {
    let key = |id| {
        CacheKey::new(
            fontdb::ID::dummy(),
            id,
            12.,
            (0., 0.),
            fontdb::Weight::NORMAL,
            CacheKeyFlags::empty(),
        )
        .0
    };
    let mut cache = GlyphCache::default();
    let big = || Glyph::Mask {
        offset: PointPx { x: 0, y: 0 },
        width: 1,
        spans: std::iter::repeat_with(|| Span { x0: 0, x1: 1, y: 0 })
            .take(SPAN_BYTES / size_of::<Span>() / 2 + 1)
            .collect(),
    };
    cache.insert(key(0), big());
    cache.insert(key(1), big());
    assert!(cache.bytes <= SPAN_BYTES);
    assert!(!cache.glyphs.contains_key(&key(0)));
    assert!(cache.glyphs.contains_key(&key(1)));
    for id in 2..ENTRIES as u16 + 2 {
        cache.insert(key(id), Glyph::Empty);
    }
    assert_eq!(cache.glyphs.len(), ENTRIES);
    assert_eq!(cache.fifo.len(), ENTRIES);
    assert_eq!(cache.bytes, 0);
    assert!(!cache.glyphs.contains_key(&key(1)));
}

#[test]
fn long_stream_of_unseen_glyphs_does_not_displace_reused_glyphs() {
    let key = |id| {
        CacheKey::new(
            fontdb::ID::dummy(),
            id,
            12.,
            (0., 0.),
            fontdb::Weight::NORMAL,
            CacheKeyFlags::empty(),
        )
        .0
    };
    let mut cache = GlyphCache::default();
    let recurring = [key(0), key(1), key(2)];
    for key in recurring {
        cache.insert(key, Glyph::Empty);
    }
    for id in 3..4 * ENTRIES as u16 {
        if id % 11 == 3 {
            for key in recurring {
                assert!(cache.get(&key).is_some());
            }
        }
        cache.insert(key(id), Glyph::Empty);
    }
    assert_eq!(cache.usage(), (ENTRIES, 0));
    assert_eq!(cache.fifo.len(), ENTRIES);
    assert!(cache.evictions >= 3 * ENTRIES);
    for key in recurring {
        assert!(cache.get(&key).is_some());
    }

    // If every entry is hot, the bounded sweep must still make progress.
    for id in cache.fifo.clone() {
        assert!(cache.get(&id).is_some());
    }
    cache.insert(key(4 * ENTRIES as u16), Glyph::Empty);
    assert_eq!(cache.usage(), (ENTRIES, 0));
    assert!(cache.get(&key(4 * ENTRIES as u16)).is_some());
}

#[test]
fn mask_conversion_preserves_faint_marks_and_drops_empty_images() {
    let mask = |data: Vec<u8>| {
        Glyph::from_image(Some(SwashImage {
            placement: Placement {
                left: 0,
                top: 0,
                width: data.len() as u32,
                height: 1,
            },
            content: SwashContent::Mask,
            data,
            ..SwashImage::default()
        }))
    };
    let Glyph::Mask { spans, .. } = mask(vec![0, 48, 63, 0]) else {
        panic!("mark must survive");
    };
    assert_eq!((spans[0].x0, spans[0].x1), (2, 3));
    let Glyph::Mask { spans, .. } = mask(vec![32, 120, 255, 80]) else {
        panic!("expected ink");
    };
    assert_eq!((spans[0].x0, spans[0].x1), (1, 3));
    assert!(matches!(mask(vec![0, 0]), Glyph::Empty));
}

#[test]
fn split_thin_stem_retries_once_and_keeps_only_a_centered_result() {
    let mask = |left, top, first_x: usize, fill: &[u8]| {
        let mut data = vec![0; 12 * 12];
        for y in 1..6 {
            data[y * 12 + first_x..][..fill.len()].copy_from_slice(fill);
        }
        // Strong ink elsewhere prevents the faint-mark rule from masking a lost stem.
        data[9 * 12 + 2] = 200;
        SwashImage {
            placement: Placement {
                left,
                top,
                width: 12,
                height: 12,
            },
            content: SwashContent::Mask,
            data,
            ..SwashImage::default()
        }
    };
    let key = CacheKey::new(
        fontdb::ID::dummy(),
        1,
        12.,
        (0., 0.),
        fontdb::Weight::NORMAL,
        CacheKeyFlags::empty(),
    )
    .0;
    for split in [[111, 111], [131, 135]] {
        let mut phases = Vec::new();
        let fixed = rasterize(
            |key| {
                phases.push(key.x_bin);
                Some(if key.x_bin == SubpixelBin::Zero {
                    mask(0, 10, 5, &split)
                } else {
                    mask(1, 10, 5, &[224])
                })
            },
            key,
        );
        assert_eq!(phases, [SubpixelBin::Zero, SubpixelBin::Two]);
        let Glyph::Mask { offset, spans, .. } = fixed else {
            panic!("expected repaired glyph");
        };
        assert_eq!(offset.x, 1);
        for y in 1..6 {
            assert_eq!(
                spans
                    .iter()
                    .filter(|s| s.y == y)
                    .map(|s| (s.x0, s.x1))
                    .collect::<Vec<_>>(),
                [(5, 6)]
            );
        }
    }

    let mut phases = Vec::new();
    let original = rasterize(
        |key| {
            phases.push(key.x_bin);
            Some(mask(0, 10, 5, &[200, 14, 210]))
        },
        key,
    );
    assert_eq!(
        phases,
        [SubpixelBin::Zero],
        "distinct strokes must not shift"
    );
    let Glyph::Mask { offset, spans, .. } = original else {
        panic!("expected original glyph");
    };
    assert_eq!(offset.x, 0);
    assert_eq!(spans.iter().filter(|s| s.y == 2).count(), 2);

    let rejected = rasterize(
        |key| {
            Some(if key.x_bin == SubpixelBin::Zero {
                mask(0, 10, 5, &[111, 111])
            } else {
                mask(1, 10, 5, &[56])
            })
        },
        key,
    );
    let Glyph::Mask { offset, spans, .. } = rejected else {
        panic!("expected original glyph");
    };
    assert_eq!(offset.x, 0);
    assert_eq!(spans.len(), 1);
}
