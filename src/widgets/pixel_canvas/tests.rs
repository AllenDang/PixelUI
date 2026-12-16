use super::*;

fn sample() -> PixelCanvas {
    let image = Image::new(
        ExtentPx {
            width: 2,
            height: 1,
        },
        vec![
            Pixel::from_straight(color(229, 172, 103)),
            Pixel::from_straight(color(71, 101, 125)),
        ],
    )
    .unwrap();
    PixelCanvas::centered(image, 7)
        .unwrap()
        .with_scaled_initial_zoom()
}

#[test]
fn scaled_initial_view_paints_and_hits_the_same_integer_texels() {
    for (scale, zoom) in [(1_f64, 7), (1.25, 9), (2., 14)] {
        let width = (80. * scale) as u32;
        let height = (40. * scale) as u32;
        let extent = ExtentPx { width, height };
        let bounds = extent.bounds().unwrap();
        let mut pixels = vec![Pixel::TRANSPARENT; (width * height) as usize];
        let mut target = Canvas::new(&mut pixels, extent, width as usize).unwrap();
        let canvas = sample();
        canvas.paint(&mut target, bounds, bounds, scale, [color(0, 0, 0); 2]);
        let left = (width as i32 - 2 * zoom) / 2;
        let top = (height as i32 - zoom) / 2;
        let pixel = |x| pixels[top as usize * width as usize + x as usize];
        let hit = |x| canvas.hit_texel_at_scale(bounds, PointPx { x, y: top }, scale);
        assert_eq!(hit(left - 1), None);
        assert_eq!(hit(left + zoom - 1), Some(Texel { x: 0, y: 0 }));
        assert_eq!(hit(left + zoom), Some(Texel { x: 1, y: 0 }));
        assert_eq!(hit(left + 2 * zoom), None);
        assert_eq!(
            pixel(left + zoom - 1),
            Pixel::from_straight(color(229, 172, 103))
        );
        assert_eq!(
            pixel(left + zoom),
            Pixel::from_straight(color(71, 101, 125))
        );
    }
}

#[test]
fn manual_camera_keeps_physical_zoom_and_anchor_after_dpi_changes() {
    let mut canvas = sample();
    let bounds = RectPx {
        left: 0,
        top: 0,
        right: 140,
        bottom: 100,
    };
    assert!(canvas.pan(1, 0, 2.));
    assert_eq!(canvas.zoom_for_scale(1.), 14);
    let point = PointPx { x: 75, y: 50 };
    let texel = canvas.hit_texel_at_scale(bounds, point, 1.25).unwrap();
    assert!(canvas.zoom_at(bounds, point, true, 1.25));
    assert_eq!(canvas.zoom_for_scale(2.), 28);
    assert_eq!(canvas.hit_texel_at_scale(bounds, point, 2.), Some(texel));
}

#[test]
fn samples_source_texels_with_rounded_alpha_recovery_and_no_background() {
    let translucent = Rgba {
        red: 251,
        green: 63,
        blue: 21,
        alpha: 128,
    };
    let opaque = color(12, 34, 56);
    let image = Image::new(
        ExtentPx {
            width: 2,
            height: 2,
        },
        vec![
            Pixel::from_straight(opaque),
            Pixel::TRANSPARENT,
            Pixel::from_straight(translucent),
            Pixel::from_straight(color(90, 80, 70)),
        ],
    )
    .unwrap();
    let mut canvas = PixelCanvas::centered(image, 7)
        .unwrap()
        .with_scaled_initial_zoom();
    assert!(canvas.pan(28, -47, 1.25));
    assert_eq!(canvas.sample_color(Texel { x: 0, y: 0 }), Some(opaque));
    assert_eq!(
        canvas.sample_color(Texel { x: 1, y: 0 }),
        Some(Rgba {
            red: 0,
            green: 0,
            blue: 0,
            alpha: 0
        })
    );
    assert_eq!(
        canvas.sample_color(Texel { x: 0, y: 1 }),
        Some(Rgba {
            blue: 22,
            red: 251,
            green: 64,
            alpha: 128
        })
    );
    assert_eq!(canvas.sample_color(Texel { x: 2, y: 0 }), None);
    assert_eq!(canvas.sample_color(Texel { x: 0, y: u32::MAX }), None);
}
