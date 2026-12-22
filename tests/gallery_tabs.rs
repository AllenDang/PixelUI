#![cfg(all(
    feature = "text-widgets",
    feature = "desktop-services",
    feature = "accessibility"
))]

#[path = "../examples/gallery.rs"]
pub mod gallery;

#[test]
fn gallery_builds_all_sections_in_one_compact_window() {
    let (window, _) = gallery::build().unwrap();
    window.validate().unwrap();
    let size = window.view.layout.as_ref().unwrap().preferred();
    assert_eq!(size.width, window.view.options.width);
    assert_eq!(size.height.max(475), window.view.options.height);
    assert!(size.width <= 880 && size.height <= 500, "{size:?}");
}

#[cfg(any(
    all(target_os = "macos", feature = "macos-native-shell-experiment"),
    all(
        target_os = "linux",
        target_env = "gnu",
        feature = "linux-native-shell-experiment"
    )
))]
#[path = "gallery_tabs/retained.rs"]
mod retained;
