use super::*;

#[test]
fn native_word_target_matches_the_rgba_pipeline_and_keeps_padding() {
    let extent = ExtentPx {
        width: 8,
        height: 6,
    };
    let background = Rgb {
        red: 10,
        green: 30,
        blue: 120,
    };
    let area = extent.bounds().unwrap();
    let src = [
        Pixel::from_straight(rgba(200, 40, 130, 77)),
        Pixel::from_straight(rgba(25, 77, 10, 255)),
    ];
    let pixmap = Pixmap::new(
        &src,
        ExtentPx {
            width: 2,
            height: 1,
        },
        2,
    )
    .unwrap();
    let draw = |canvas: &mut Canvas<'_>| {
        canvas.fill(rect(1, 0, 8, 3), rgba(100, 210, 60, 255));
        canvas.fill(rect(4, 2, 6, 6), rgba(17, 14, 250, 120));
        canvas.blit_nearest(&pixmap, rect(-2, 2, 7, 6), rect(2, 1, 8, 5));
        #[cfg(feature = "widgets")]
        canvas.blit_integer_over_checker(
            &pixmap,
            (-2, 1),
            3,
            rect(0, 4, 6, 6),
            [rgba(20, 80, 55, 255), rgba(80, 17, 91, 255)],
        );
        canvas.clear(rect(0, 5, 2, 6));
    };
    let mut expected = [0xff_u32; 10 * 6];
    let mut scratch = [Pixel::TRANSPARENT; 10 * 6];
    let mut canvas = Canvas::new(&mut scratch, extent, 10).unwrap();
    draw(&mut canvas);
    canvas
        .write_xrgb(area, background, &mut expected, 10)
        .unwrap();

    let mut direct = [0xff_u32; 10 * 6];
    let mut canvas = Canvas::new_native_words(&mut direct, extent, 10).unwrap();
    draw(&mut canvas);
    canvas.finish_native_words(background);
    assert_eq!(expected, direct);
}

#[test]
fn direct_native_patch_preserves_already_flattened_words_and_stride_padding() {
    let extent = ExtentPx {
        width: 4,
        height: 3,
    };
    let area = rect(1, 1, 3, 3);
    let background = Rgb {
        red: 21,
        green: 44,
        blue: 83,
    };
    let translucent = rgba(143, 75, 201, 102);
    let mut words = [0x00_12_34_56; 18];
    let mut expected = words;
    let mut pixels = [Pixel::TRANSPARENT; 18];
    let mut source = Canvas::new(&mut pixels, extent, 6).unwrap();
    source.fill(area, translucent);
    source
        .write_xrgb(area, background, &mut expected, 6)
        .unwrap();
    let mut direct = Canvas::new_native_region(&mut words, extent, 6, area).unwrap();
    direct.fill(extent.bounds().unwrap(), translucent);
    direct.finish_native_words(background);
    assert_eq!(words, expected);
}

#[cfg(feature = "widgets")]
#[test]
fn checker_blit_matches_scalar_across_clip_tiles_and_image_edges() {
    let extent = ExtentPx {
        width: 543,
        height: 41,
    };
    let src_extent = ExtentPx {
        width: 39,
        height: 3,
    };
    let src: Vec<_> = (0..117)
        .map(|i| Pixel::from_straight(rgba(i, 255 - i, i * 2, [0, 128, 255][i as usize % 3])))
        .collect();
    let image = Pixmap::new(&src, src_extent, 39).unwrap();
    let checker = [rgba(10, 20, 90, 255), rgba(100, 61, 12, 255)];
    let clip = rect(17, 3, 541, 39);
    for ((ox, oy), zoom) in [
        ((-3, -11), 16),
        ((23, 7), 1),
        ((27, -2), 3),
        ((-1000, 51), 16),
    ] {
        let mut pixels = vec![Pixel::TRANSPARENT; 545 * 41];
        Canvas::new(&mut pixels, extent, 545)
            .unwrap()
            .blit_integer_over_checker(&image, (ox, oy), zoom, clip, checker);
        for (i, &actual) in pixels.iter().enumerate() {
            let x = (i % 545) as i32;
            let y = (i / 545) as i32;
            let expected =
                if (clip.left..clip.right).contains(&x) && (clip.top..clip.bottom).contains(&y) {
                    let background = Pixel::from_straight(checker[((x / 8 + y / 8) % 2) as usize]);
                    let sx = (i64::from(x) - ox).div_euclid(i64::from(zoom));
                    let sy = (i64::from(y) - oy).div_euclid(i64::from(zoom));
                    if (0..39).contains(&sx) && (0..3).contains(&sy) {
                        src[(sy * 39 + sx) as usize].over(background)
                    } else {
                        background
                    }
                } else {
                    Pixel::TRANSPARENT
                };
            assert_eq!(actual, expected, "{x},{y} at {zoom}x and origin {ox},{oy}");
        }
    }
}

fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RectPx {
    RectPx {
        left,
        top,
        right,
        bottom,
    }
}

fn rgba(red: u8, green: u8, blue: u8, alpha: u8) -> Rgba {
    Rgba {
        red,
        green,
        blue,
        alpha,
    }
}

#[test]
fn layout_validation_checks_stride_last_row_and_overflow() {
    let extent = ExtentPx {
        width: 2,
        height: 2,
    };
    assert!(matches!(
        Pixmap::new(&[Pixel::TRANSPARENT; 4], extent, 1),
        Err(RasterError::StrideTooSmall {
            minimum: 2,
            actual: 1
        })
    ));
    assert!(matches!(
        Pixmap::new(&[Pixel::TRANSPARENT; 4], extent, 3),
        Err(RasterError::SliceTooShort {
            minimum: 5,
            actual: 4
        })
    ));
    assert!(Pixmap::new(&[Pixel::TRANSPARENT; 5], extent, 3).is_ok());
    assert!(matches!(
        Pixmap::new(&[], extent, usize::MAX),
        Err(RasterError::PixelCountOverflow)
    ));
    assert!(matches!(
        Pixmap::new(
            &[],
            ExtentPx {
                width: i32::MAX as u32 + 1,
                height: 0
            },
            usize::MAX
        ),
        Err(RasterError::ExtentTooLarge)
    ));
    assert!(
        Pixmap::new(
            &[],
            ExtentPx {
                width: 0,
                height: 2
            },
            1
        )
        .is_ok()
    );
}

#[test]
fn source_over_preserves_rgba_premultiplication() {
    let red = Pixel::from_straight(rgba(255, 0, 0, 128));
    let blue = Pixel::from_straight(rgba(0, 0, 255, 128));
    assert_eq!(red.rgba(), [128, 0, 0, 128]);
    assert_eq!(red.over(blue).rgba(), [128, 0, 64, 192]);
    for alpha in 0..=255 {
        let gray = Pixel::from_straight(rgba(255, 255, 255, alpha));
        let blended = gray.over(blue).rgba();
        assert!(blended[..3].iter().all(|&channel| channel <= blended[3]));
    }
}

#[test]
fn packed_channel_scaling_matches_all_scalar_products_without_cross_talk() {
    for coverage in 0..=255u8 {
        for channel in 0..=255u8 {
            let channels = [channel, !channel, channel.rotate_left(1), 255];
            let expected = channels.map(|value| multiply(value, coverage));
            assert_eq!(
                scale_channels(u32::from_be_bytes(channels), coverage).to_be_bytes(),
                expected
            );
            assert_eq!(
                Pixel::from_straight(rgba(channels[0], channels[1], channels[2], coverage)).rgba(),
                [expected[0], expected[1], expected[2], coverage]
            );
        }
    }
}

#[test]
fn packed_word_source_over_matches_scalar_channels_for_all_alpha_pairs() {
    for source_alpha in 0..=255u8 {
        for dest_alpha in 0..=255u8 {
            let source = Pixel::from_straight(rgba(255, 72, 198, source_alpha));
            let dest = Pixel::from_straight(rgba(255, 218, 12, dest_alpha));
            let src = source.rgba();
            let dst = dest.rgba();
            let expected = std::array::from_fn(|i| src[i] + multiply(dst[i], 255 - source_alpha));
            assert_eq!(source.over(dest).rgba(), expected);
        }
    }
}

#[test]
fn clipped_fills_and_clear_never_touch_padding() {
    let sentinel = Pixel::from_straight(rgba(5, 6, 7, 255));
    let mut storage = [sentinel; 6];
    let mut canvas = Canvas::new(
        &mut storage,
        ExtentPx {
            width: 2,
            height: 2,
        },
        3,
    )
    .unwrap();
    canvas.fill(rect(-20, 0, 1, 30), rgba(255, 0, 0, 255));
    canvas.clear(rect(0, 1, 1, 2));
    canvas.fill(rect(2, 2, 1, 1), rgba(0, 0, 0, 255));
    assert_eq!(
        storage,
        [
            Pixel::from_straight(rgba(255, 0, 0, 255)),
            sentinel,
            sentinel,
            Pixel::TRANSPARENT,
            sentinel,
            sentinel
        ]
    );
}

#[test]
fn nearest_map_uses_pixel_centers_and_is_invariant_under_clip() {
    let red = Pixel::from_straight(rgba(255, 0, 0, 255));
    let green = Pixel::from_straight(rgba(0, 255, 0, 255));
    let blue = Pixel::from_straight(rgba(0, 0, 255, 255));
    let pixels = [red, green, Pixel::TRANSPARENT, blue, red];
    let bitmap = Pixmap::new(
        &pixels,
        ExtentPx {
            width: 2,
            height: 2,
        },
        3,
    )
    .unwrap();
    let extent = ExtentPx {
        width: 3,
        height: 3,
    };
    let mut target = [Pixel::TRANSPARENT; 9];
    let dst = rect(0, 0, 3, 3);
    let mut canvas = Canvas::new(&mut target, extent, 3).unwrap();
    canvas.blit_nearest(&bitmap, dst, rect(1, 0, 3, 2));
    assert_eq!(
        target,
        [
            Pixel::TRANSPARENT,
            green,
            green,
            Pixel::TRANSPARENT,
            red,
            red,
            Pixel::TRANSPARENT,
            Pixel::TRANSPARENT,
            Pixel::TRANSPARENT
        ]
    );
    let mut canvas = Canvas::new(&mut target, extent, 3).unwrap();
    canvas.blit_nearest(&bitmap, rect(-1, -1, 2, 2), rect(0, 0, 1, 1));
    assert_eq!(target[0], red);
}

#[test]
fn incremental_sampling_agrees_with_scalar_formula() {
    for source in 1..=32u32 {
        for dest in 1..=30i32 {
            let mut samples = AxisSamples::new(source, -2, dest - 2, -2);
            for offset in 0..dest {
                let expected = ((2 * offset as u32 + 1) * source / (2 * dest as u32)) as usize;
                assert_eq!(samples.take(), expected);
            }
        }
    }
    let mut axis = AxisSamples::new(i32::MAX as u32, i32::MIN, i32::MAX, i32::MAX - 1);
    assert_eq!(axis.take(), i32::MAX as usize - 1);
}

#[test]
fn xrgb_conversion_composites_over_opaque_background_and_clips_writes() {
    let mut pixels = [Pixel::from_straight(rgba(255, 0, 0, 128)); 4];
    let canvas = Canvas::new(
        &mut pixels,
        ExtentPx {
            width: 2,
            height: 2,
        },
        2,
    )
    .unwrap();
    let mut output = [0xffff_ffff; 6];
    let background = Rgb {
        red: 0,
        green: 64,
        blue: 255,
    };
    canvas
        .write_xrgb(rect(-4, 0, 1, 2), background, &mut output, 3)
        .unwrap();
    assert_eq!(
        output,
        [
            0x0080_207f,
            0xffff_ffff,
            0xffff_ffff,
            0x0080_207f,
            0xffff_ffff,
            0xffff_ffff
        ]
    );
    assert!(matches!(
        canvas.write_xrgb(rect(0, 0, 1, 1), background, &mut [0; 4], 3),
        Err(RasterError::SliceTooShort {
            minimum: 5,
            actual: 4
        })
    ));
}

const ONE: SliceInsetsPx = SliceInsetsPx {
    left: 1,
    top: 1,
    right: 1,
    bottom: 1,
};

#[test]
fn nine_slice_preserves_corners_and_extends_the_center() {
    let source =
        std::array::from_fn::<_, 9, _>(|i| Pixel::from_straight(rgba(i as u8 + 1, 0, 0, 255)));
    let image = Pixmap::new(
        &source,
        ExtentPx {
            width: 3,
            height: 3,
        },
        3,
    )
    .unwrap();
    let extent = ExtentPx {
        width: 5,
        height: 4,
    };
    let mut pixels = [Pixel::TRANSPARENT; 20];
    let dst = rect(0, 0, 5, 4);
    Canvas::new(&mut pixels, extent, 5)
        .unwrap()
        .blit_nine_slice(&image, dst, ONE, dst)
        .unwrap();
    let expected = [1, 2, 2, 2, 3, 4, 5, 5, 5, 6, 4, 5, 5, 5, 6, 7, 8, 8, 8, 9];
    assert_eq!(pixels.map(|pixel| pixel.rgba()[0]), expected);
    let mut cropped = [Pixel::TRANSPARENT; 20];
    let clip = rect(2, 1, 4, 3);
    Canvas::new(&mut cropped, extent, 5)
        .unwrap()
        .blit_nine_slice(&image, dst, ONE, clip)
        .unwrap();
    for (index, pixel) in cropped.into_iter().enumerate() {
        let inside = (2..4).contains(&(index % 5)) && (1..3).contains(&(index / 5));
        assert_eq!(
            pixel,
            if inside {
                pixels[index]
            } else {
                Pixel::TRANSPARENT
            }
        );
    }
}

#[test]
fn undersized_nine_slice_collapses_center_without_overlap_and_rejects_bad_borders() {
    let source =
        std::array::from_fn::<_, 9, _>(|i| Pixel::from_straight(rgba(i as u8 + 1, 0, 0, 255)));
    let extent = ExtentPx {
        width: 3,
        height: 3,
    };
    let image = Pixmap::new(&source, extent, 3).unwrap();
    let mut pixels = [Pixel::TRANSPARENT; 3];
    let dst = rect(0, 0, 1, 3);
    let mut canvas = Canvas::new(
        &mut pixels,
        ExtentPx {
            width: 1,
            height: 3,
        },
        1,
    )
    .unwrap();
    let bad = SliceInsetsPx { right: 2, ..ONE };
    assert_eq!(
        canvas.blit_nine_slice(&image, dst, bad, dst),
        Err(RasterError::InvalidInsets {
            extent,
            insets: bad
        })
    );
    assert_eq!(canvas.pixels, &[Pixel::TRANSPARENT; 3]);
    canvas.blit_nine_slice(&image, dst, ONE, dst).unwrap();
    assert_eq!(pixels.map(|pixel| pixel.rgba()[0]), [3, 6, 9]);
}
