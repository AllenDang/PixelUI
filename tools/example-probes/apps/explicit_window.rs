fn main() -> Result<(), Box<dyn std::error::Error>> {
    pixelui::run_blank_window(pixelui::WindowOptions {
        title: String::from("像素 \"編集\" 경로\\제목"),
        width: 640,
        height: 400,
    })
}
