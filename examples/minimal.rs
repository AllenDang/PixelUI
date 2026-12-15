fn main() -> Result<(), Box<dyn std::error::Error>> {
    pixelui::run_blank_window(pixelui::WindowOptions::default())
}

#[test]
fn zero_width_is_rejected_before_opening_the_native_window() {
    let options = pixelui::WindowOptions {
        width: 0,
        ..Default::default()
    };
    let error = pixelui::run_blank_window(options).unwrap_err();
    assert_eq!(error.to_string(), "window dimensions must be nonzero");
}
