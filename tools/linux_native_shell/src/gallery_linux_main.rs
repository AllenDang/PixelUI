//! Complete Gallery on either experimental native Linux shell, with upstream AT-SPI.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    pixelui_linux_native_shell_probe::gallery_linux::run()
}
