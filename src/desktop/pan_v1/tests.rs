use super::*;

#[test]
fn schedule_uses_exact_absolute_deadlines() {
    let origin = Instant::now();
    for n in 1..RUN_END {
        let at = deadline(origin, n);
        assert_eq!(latest(origin, at), n);
        assert_eq!(latest(origin, at - Duration::from_nanos(1)), n - 1);
    }
    assert_eq!(deadline(origin, WARMUP) - origin, Duration::from_secs(5));
    assert_eq!(deadline(origin, RUN_END) - origin, Duration::from_secs(35));
}

#[test]
fn published_fixture_is_pinned_and_contains_all_alpha_classes() {
    let source = texels();
    assert_eq!(source.len(), 256 * 256);
    assert_eq!(fixture_hash(&source), FIXTURE_HASH);
    for alpha in [0, 64, 255] {
        assert!(source.iter().any(|p| p[3] == alpha));
    }
    assert_ne!(source[1], source[256]);
}

#[test]
fn both_pinned_layouts_route_a_real_drag_without_focusing_the_canvas() {
    for size in [Size::Hd, Size::Uhd] {
        let (mut panel, fixture) = fixture(size).unwrap();
        arrange(&mut panel, fixture.extent, 1.25).unwrap();
        panel
            .apply_input(Input::WindowFocused { focused: true })
            .unwrap();
        prime(&mut panel, &fixture).unwrap();
        assert_eq!(panel.model.scene.focus(), Some(fixture.editor));
        assert_eq!(panel.model.scene.capture_owner(), Some(fixture.canvas));
    }
}

#[test]
fn submitted_buffer_oracle_detects_a_bad_word_after_successful_cpu_paint() {
    let (mut panel, fixture) = fixture(Size::Hd).unwrap();
    let extent = fixture.extent;
    let viewport = extent.bounds().unwrap();
    let stride = extent.width as usize;
    let id = 0;
    arrange(&mut panel, extent, 1.).unwrap();
    panel
        .apply_input(Input::WindowFocused { focused: true })
        .unwrap();
    prime(&mut panel, &fixture).unwrap();
    panel
        .apply_input(Input::PointerMoved {
            position: pointer(extent, id),
        })
        .unwrap();
    let mut pixels = vec![Pixel::TRANSPARENT; stride * extent.height as usize];
    repaint_pixels(
        &mut panel.model.scene,
        &mut pixels,
        extent,
        viewport,
        panel.widgets.as_mut().map(|state| (state, 1.)),
    )
    .unwrap();
    Oracle::default()
        .compare(&fixture, id, OracleFrame::Rgba(&pixels))
        .unwrap();

    let mut words = vec![0; pixels.len()];
    Canvas::new(&mut pixels, extent, stride)
        .unwrap()
        .write_xrgb(viewport, panel.model.background, &mut words, stride)
        .unwrap();
    Oracle::default()
        .compare(
            &fixture,
            id,
            OracleFrame::Native {
                words: &words,
                stride,
            },
        )
        .unwrap();

    // The CPU oracle still passes, but mutating the acquired buffer simulates
    // a conversion or buffer-age repair defect before a successful submission.
    for bad_bits in [0x0001_0000, 0xff00_0000] {
        words[2 * stride + 1] ^= bad_bits;
        let result = Oracle::default().compare(
            &fixture,
            id,
            OracleFrame::Native {
                words: &words,
                stride,
            },
        );
        assert!(
            matches!(result, Err(SceneAppError::Benchmark(message)) if message.contains("pixel (1,2)"))
        );
        words[2 * stride + 1] ^= bad_bits;
    }
    Oracle::default()
        .compare(&fixture, id, OracleFrame::Rgba(&pixels))
        .unwrap();
}
