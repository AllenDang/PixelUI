use pixelui::raster::{Canvas, ExtentPx, Pixel, Pixmap, RasterError, Rgb};
use pixelui::scene::{RectPx, Rgba};

fn main() -> Result<(), RasterError> {
    let alpha = 128;
    let texels = [Pixel::from_straight(Rgba {
        red: 255,
        green: 0,
        blue: 0,
        alpha,
    })];
    assert_eq!(texels[0].rgba(), [alpha, 0, 0, alpha]);
    let bitmap = Pixmap::new(
        &texels,
        ExtentPx {
            width: 1,
            height: 1,
        },
        1,
    )?;
    let extent = ExtentPx {
        width: 2,
        height: 1,
    };
    let full = RectPx {
        left: 0,
        top: 0,
        right: 2,
        bottom: 1,
    };
    let left_pixel = RectPx { right: 1, ..full };
    let mut pixels = [Pixel::TRANSPARENT; 2];
    let mut canvas = Canvas::new(&mut pixels, extent, 2)?;
    canvas.fill(
        full,
        Rgba {
            red: 0,
            green: 0,
            blue: 255,
            alpha: 255,
        },
    );
    canvas.clear(left_pixel);
    canvas.blit_nearest(&bitmap, full, left_pixel);
    let mut xrgb = [0; 2];
    canvas.write_xrgb(
        full,
        Rgb {
            red: 0,
            green: 0,
            blue: 0,
        },
        &mut xrgb,
        2,
    )?;
    assert_eq!(xrgb, [u32::from(alpha) << 16, 0x0000_00ff]);
    Ok(())
}
