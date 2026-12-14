use super::*;
use crate::raster::Pixel;

#[test]
fn clipped_mixed_script_glyphs_match_the_upstream_pixel_callback() {
    let extent = ExtentPx {
        width: 134,
        height: 76,
    };
    let stride = 141;
    let area = RectPx {
        left: -3,
        top: -2,
        right: 131,
        bottom: 72,
    };
    let clip = RectPx {
        left: 4,
        top: 1,
        right: 122,
        bottom: 58,
    };
    let ink = Rgba {
        red: 113,
        green: 72,
        blue: 235,
        alpha: 163,
    };
    let under = Pixel::from_straight(Rgba {
        red: 21,
        green: 26,
        blue: 33,
        alpha: 179,
    });
    let mut engine = FontEngine::new();
    for (overflow, font, pixel_text) in [
        (LabelOverflow::Wrap, 16., false),
        (LabelOverflow::Ellipsis, 22.5, true),
        (LabelLayout::default().overflow, 13.75, true),
    ] {
        let layout = LabelLayout {
            align: LabelAlign::Right,
            overflow,
        };
        let mut actual = vec![under; stride * extent.height as usize];
        let mut expected = actual.clone();
        engine.draw_label(
            &mut Canvas::new(&mut actual, extent, stride).unwrap(),
            "é سلام 前橋後 서울 😀 · ABC 👩🏽‍💻",
            area,
            clip,
            (font, ink, pixel_text),
            layout,
        );
        let offset_y = if overflow == LabelOverflow::Wrap {
            0
        } else {
            (area
                .bottom
                .abs_diff(area.top)
                .saturating_sub((font * 1.22f32).ceil() as u32)
                / 2) as i32
        };
        let mut canvas = Canvas::new(&mut expected, extent, stride).unwrap();
        engine.label.draw(
            &mut engine.fonts,
            &mut engine.cache,
            rgba(ink),
            |x, y, w, h, color| {
                let left = area.left + x;
                let top = area.top + offset_y + y;
                if let Some(rect) = (RectPx {
                    left,
                    top,
                    right: left + w as i32,
                    bottom: top + h as i32,
                })
                .intersect(clip)
                {
                    canvas.fill(rect, from_color(color));
                }
            },
        );
        assert!(expected.iter().any(|&p| p != under), "{overflow:?}");
        assert_eq!(actual, expected, "{overflow:?}");
    }
}
