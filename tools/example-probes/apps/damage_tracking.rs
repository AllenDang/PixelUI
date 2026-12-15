use pixelui::damage::DamageJournal;
use pixelui::raster::{ExtentPx, RasterError};
use pixelui::scene::RectPx;

fn main() -> Result<(), RasterError> {
    let extent = ExtentPx {
        width: 8,
        height: 8,
    };
    let full = RectPx {
        left: 0,
        top: 0,
        right: 8,
        bottom: 8,
    };
    let change = RectPx {
        left: 1,
        top: 1,
        right: 3,
        bottom: 3,
    };
    let mut journal = DamageJournal::default();
    let first = journal.plan(extent, 0, None)?;
    assert_eq!(first.repaint(), Some(full));
    first.confirm();
    let next = journal.plan(extent, 1, Some(change))?;
    assert_eq!(next.repaint(), Some(change));
    next.confirm();
    let reused = journal.plan(extent, 2, None)?;
    assert_eq!(reused.repaint(), Some(change));
    reused.confirm();
    journal.invalidate();
    assert_eq!(journal.plan(extent, 1, None)?.repaint(), Some(full));
    Ok(())
}
