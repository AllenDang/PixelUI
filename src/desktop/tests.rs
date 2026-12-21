#[cfg(target_os = "macos")]
use super::presentation::{RASTER_IDLE_DELAY, repaint_pixels};
use super::*;
use super::{
    presentation::{BIG_RASTER_PIXELS, resize_cpu_pixels},
    window_input::normalize_key,
};

#[test]
fn native_repeat_does_not_rearm_space_but_drives_navigation() {
    let modifiers = ModifiersState::empty();
    assert_eq!(
        normalize_key(NativeKey::Named(NamedKey::Space), modifiers, false),
        Some(Key::Space)
    );
    assert_eq!(
        normalize_key(NativeKey::Named(NamedKey::Space), modifiers, true),
        None
    );
    assert_eq!(
        normalize_key(NativeKey::Named(NamedKey::ArrowRight), modifiers, true),
        Some(Key::Right)
    );
}

#[test]
fn alt_arrows_are_distinct_from_ordinary_navigation() {
    for (named, plain, modified) in [
        (NamedKey::ArrowUp, Key::Up, Key::MoveUp),
        (NamedKey::ArrowDown, Key::Down, Key::MoveDown),
    ] {
        assert_eq!(
            normalize_key(NativeKey::Named(named), ModifiersState::empty(), false),
            Some(plain)
        );
        assert_eq!(
            normalize_key(NativeKey::Named(named), ModifiersState::ALT, true),
            Some(modified)
        );
    }
}

#[test]
fn large_window_shrink_releases_cpu_capacity() {
    let mut pixels = Vec::new();
    resize_cpu_pixels(&mut pixels, BIG_RASTER_PIXELS * 2).unwrap();
    let old_capacity = pixels.capacity();
    resize_cpu_pixels(&mut pixels, 100).unwrap();
    assert_eq!(pixels.len(), 100);
    assert!(pixels.capacity() < old_capacity / 2);
    assert!(pixels.iter().all(|&pixel| pixel == Pixel::TRANSPARENT));
}

#[cfg(target_os = "macos")]
#[test]
fn quiet_raster_reclaims_once_and_a_later_repaint_restores_the_frame() {
    let extent = ExtentPx {
        width: 32,
        height: 20,
    };
    let bounds = extent.bounds().unwrap();
    let color = Rgba {
        red: 13,
        green: 74,
        blue: 203,
        alpha: 255,
    };
    let mut scene = Scene::new(bounds).unwrap();
    scene
        .insert(crate::scene::NodeSpec {
            parent: None,
            bounds,
            fill: color,
            visible: true,
            hit_testable: false,
            focusable: false,
        })
        .unwrap();
    scene.take_damage();
    let mut panel = Panel::from(SceneWindow {
        options: WindowOptions::default(),
        scene,
        layout: None,
        background: Rgb {
            red: 0,
            green: 0,
            blue: 0,
        },
    });
    panel.extent = Some(extent);
    panel.painted_scale = Some(1.);
    panel.pixels = vec![Pixel::from_straight(color); 32 * 20];
    let expected = panel.pixels.clone();
    let start = std::time::Instant::now();
    let deadline = start + RASTER_IDLE_DELAY;
    panel.raster_idle_at = Some(deadline);
    assert_eq!(panel.reclaim_quiet_raster(start), Some(deadline));
    assert_eq!(panel.pixels, expected);
    assert_eq!(panel.reclaim_quiet_raster(deadline), None);
    assert_eq!(panel.raster_idle_at, None);
    assert_eq!(panel.extent, Some(extent));
    assert_eq!(panel.painted_scale, None);
    assert_eq!(panel.model.scene.take_damage(), None);
    assert_eq!(panel.pixels.capacity(), 0);
    resize_cpu_pixels(&mut panel.pixels, 32 * 20).unwrap();
    repaint_pixels(
        &mut panel.model.scene,
        &mut panel.pixels,
        extent,
        bounds,
        #[cfg(feature = "widgets")]
        None,
    )
    .unwrap();
    assert_eq!(panel.pixels, expected);
}

#[test]
fn rejects_bad_window_configs_before_starting_event_loop() {
    assert!(matches!(
        run_scene_windows(Vec::new()),
        Err(SceneAppError::NoWindows)
    ));
    let scene = Scene::new(
        ExtentPx {
            width: 1,
            height: 1,
        }
        .bounds()
        .unwrap(),
    )
    .unwrap();
    let options = WindowOptions {
        width: 0,
        ..WindowOptions::default()
    };
    let background = Rgb {
        red: 0,
        green: 0,
        blue: 0,
    };
    let windows = vec![SceneWindow {
        options,
        scene,
        layout: None,
        background,
    }];
    assert!(matches!(
        run_scene_windows(windows),
        Err(SceneAppError::WindowSizeZero { index: 0 })
    ));
}
