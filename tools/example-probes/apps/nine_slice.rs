use pixelui::raster::{Canvas, ExtentPx, Pixel, Pixmap, RasterError, SliceInsetsPx};
use pixelui::scene::{RectPx, Rgba};

fn main() -> Result<(), RasterError> {
    let colors = [20, 100, 220].map(|red| {
        Pixel::from_straight(Rgba {
            red,
            green: 0,
            blue: 0,
            alpha: 255,
        })
    });
    let image = Pixmap::new(
        &colors,
        ExtentPx {
            width: 3,
            height: 1,
        },
        3,
    )?;
    let mut output = [Pixel::TRANSPARENT; 5];
    let area = RectPx {
        left: 0,
        top: 0,
        right: 5,
        bottom: 1,
    };
    Canvas::new(
        &mut output,
        ExtentPx {
            width: 5,
            height: 1,
        },
        5,
    )?
    .blit_nine_slice(
        &image,
        area,
        SliceInsetsPx {
            left: 1,
            top: 0,
            right: 1,
            bottom: 0,
        },
        area,
    )?;
    assert_eq!(
        output,
        [colors[0], colors[1], colors[1], colors[1], colors[2]]
    );
    Ok(())
}
