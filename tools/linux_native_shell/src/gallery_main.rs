//! Separate size and parity artifact: a real Gallery on the experimental X11 runner.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    pixelui_linux_native_shell_probe::run_x11_gallery()
}
