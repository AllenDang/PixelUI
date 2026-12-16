use super::*;
use crate::raster::{ExtentPx, Pixel, Pixmap};

#[test]
fn catalog_and_const_patterns_have_one_bit_per_pixel() {
    const MARK: Icon = match Icon::from_pattern(&["#.", " #"]) {
        Some(icon) => icon,
        None => panic!("invalid test artwork"),
    };
    assert_eq!(size_of::<Icon>(), 32);
    assert_eq!(MARK.0[7..9], [0x0100, 0x0080]);
    assert_eq!(MARK.0.iter().map(|row| row.count_ones()).sum::<u32>(), 2);
    for invalid in [
        &[][..],
        &[""],
        &["#", ".."],
        &["é"],
        &["\t"],
        &["#"; 17],
        &["................."],
    ] {
        assert!(Icon::from_pattern(invalid).is_none(), "{invalid:?}");
    }
    assert!(Icon::named("not-a-builtin").is_none());
    assert!(BUILTIN_ICONS.windows(2).all(|pair| pair[0].0 < pair[1].0));
    for &(name, icon) in BUILTIN_ICONS {
        assert_eq!(Icon::named(name), Some(icon));
        assert!(icon.0.iter().any(|&row| row != 0));
    }
}

#[test]
fn direct_mask_matches_reference_blit_at_multiple_scales_and_clip_rectangles() {
    let icon = Icon::named("folder-open").unwrap();
    let color = Rgba {
        red: 228,
        green: 15,
        blue: 89,
        alpha: 140,
    };
    let background = Pixel::from_straight(Rgba {
        red: 34,
        green: 38,
        blue: 12,
        alpha: 255,
    });
    let source = std::array::from_fn::<_, 256, _>(|index| {
        if icon.0[index / 16] & (0x8000 >> (index % 16)) != 0 {
            Pixel::from_straight(color)
        } else {
            Pixel::TRANSPARENT
        }
    });
    let pixmap = Pixmap::new(
        &source,
        ExtentPx {
            width: 16,
            height: 16,
        },
        16,
    )
    .unwrap();
    let extent = ExtentPx {
        width: 40,
        height: 40,
    };
    for side in [1, 8, 16, 20, 32] {
        let rect = RectPx {
            left: -2,
            top: 2,
            right: -2 + side,
            bottom: 2 + side,
        };
        for clip in [
            RectPx {
                left: 0,
                top: 0,
                right: 40,
                bottom: 40,
            },
            RectPx {
                left: 3,
                top: 4,
                right: 18,
                bottom: 29,
            },
        ] {
            let mut actual = [background; 1600];
            let mut expected = actual;
            let style = IconStyle {
                icon,
                side: 16,
                tint: None,
            };
            style.paint(
                &mut Canvas::new(&mut actual, extent, 40).unwrap(),
                rect,
                clip,
                color,
                true,
            );
            Canvas::new(&mut expected, extent, 40)
                .unwrap()
                .blit_nearest(&pixmap, rect, clip);
            assert!(actual == expected, "side={side}, clip={clip:?}");
        }
    }
}
