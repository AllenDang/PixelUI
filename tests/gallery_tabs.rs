#[path = "../examples/gallery.rs"]
pub mod gallery;

#[test]
fn gallery_builds_all_sections_in_one_window_sized_for_studio() {
    let (window, _) = gallery::build().unwrap();
    window.validate().unwrap();
    let size = window.view.layout.as_ref().unwrap().preferred();
    let [width, height] = gallery::workspace::STUDIO_WINDOW_SIZE;
    assert_eq!(
        [window.view.options.width, window.view.options.height],
        [width, height]
    );
    assert!(size.width <= width && size.height <= height, "{size:?}");
}

#[cfg(any(target_os = "macos", all(target_os = "linux", target_env = "gnu")))]
#[path = "gallery_tabs/retained.rs"]
mod retained;
