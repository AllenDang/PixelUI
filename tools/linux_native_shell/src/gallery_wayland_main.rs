//! Separate size and parity artifact: the real Gallery on the native Wayland experiment.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    pixelui_linux_native_shell_probe::run_wayland_gallery()
}
