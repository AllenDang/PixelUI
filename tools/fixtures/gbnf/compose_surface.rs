use pixelui::{
    damage::DamageJournal,
    raster::{Canvas, ExtentPx, Pixel, Pixmap, Rgb, SliceInsetsPx},
    scene::{RectPx, Rgba},
};
use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    let extent = ExtentPx {
        width: 4,
        height: 4,
    };
    let full = extent.bounds()?;
    let center = RectPx {
        top: 1,
        left: 1,
        bottom: 3,
        right: 3,
    };
    let border = Pixel::from_straight(Rgba {
        red: 255,
        green: 0,
        blue: 0,
        alpha: 255,
    });
    let mut tile = [border; 9];
    tile[4] = Pixel::from_straight(Rgba {
        red: 0,
        green: 255,
        blue: 0,
        alpha: 255,
    });
    let pixmap = Pixmap::new(
        &tile,
        ExtentPx {
            width: 3,
            height: 3,
        },
        3,
    )?;
    let mut plane = [Pixel::TRANSPARENT; 16];
    let mut canvas = Canvas::new(&mut plane, extent, 4)?;
    let background = Rgb {
        red: 0,
        green: 0,
        blue: 0,
    };
    let mut words = [0; 16];
    let mut damage = DamageJournal::default();
    {
        let failed_submit = damage.plan(extent, 0, Some(center))?;
        assert_eq!(failed_submit.repaint(), Some(full));
    }
    let retry = damage.plan(extent, 1, Some(center))?;
    assert_eq!(retry.repaint(), Some(full));
    canvas.blit_nine_slice(
        &pixmap,
        full,
        SliceInsetsPx {
            left: 1,
            top: 1,
            right: 1,
            bottom: 1,
        },
        full,
    )?;
    canvas.write_xrgb(full, background, &mut words, 4)?;
    assert_eq!(words[0], 0x00ff_0000);
    assert_eq!(words[5], 0x0000_ff00);
    retry.confirm();
    let unchanged = damage.plan(extent, 1, None)?;
    assert_eq!(unchanged.repaint(), None);
    unchanged.confirm();
    Ok(())
}

#[test]
fn only_confirmed_present_advances_damage() {
    main().unwrap();
}
