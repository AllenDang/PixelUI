//! CPU-only retained drawing with a simulated two-buffer presenter. No widget features.
use pixelui::{
    damage::DamageJournal,
    raster::{Canvas, ExtentPx, Pixel, Pixmap, RasterError, SliceInsetsPx},
    scene::{NodeId, NodeSpec, RectPx, Rgba, Scene},
};

const EXTENT: ExtentPx = ExtentPx {
    width: 12,
    height: 4,
};
const STRIDE: usize = 14; // pixels, including padding
const BLUE: Rgba = Rgba {
    red: 0,
    green: 0,
    blue: 200,
    alpha: 255,
};
const CLEAR: Rgba = Rgba {
    red: 0,
    green: 0,
    blue: 0,
    alpha: 0,
};

fn badge(left: i32) -> RectPx {
    RectPx {
        left,
        top: 1,
        right: left + 4,
        bottom: 3,
    }
}

fn paint(
    scene: &mut Scene,
    card: NodeId,
    dirty: RectPx,
    pixels: &mut [Pixel],
) -> Result<(), RasterError> {
    let texels = [20, 100, 220].map(|red| Pixel::from_straight(Rgba { red, ..BLUE }));
    let source = Pixmap::new(
        &texels,
        ExtentPx {
            width: 3,
            height: 1,
        },
        3,
    )?;
    let mut canvas = Canvas::new(pixels, EXTENT, STRIDE)?;
    canvas.clear(dirty);
    for fill in scene.paint_commands() {
        let Some(clip) = fill.bounds.intersect(dirty) else {
            continue;
        };
        if fill.node == card {
            canvas.blit_nine_slice(
                &source,
                fill.layout_bounds,
                SliceInsetsPx {
                    left: 1,
                    top: 0,
                    right: 1,
                    bottom: 0,
                },
                clip,
            )?;
        } else {
            canvas.fill(clip, fill.color);
        }
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let viewport = EXTENT.bounds()?;
    let mut scene = Scene::new(viewport)?;
    let base = NodeSpec {
        parent: None,
        bounds: viewport,
        visible: true,
        hit_testable: false,
        focusable: false,
        fill: BLUE,
    };
    let root = scene.insert(base)?;
    let card = scene.insert(NodeSpec {
        parent: Some(root),
        bounds: badge(1),
        fill: CLEAR,
        ..base
    })?;
    let mut journal = DamageJournal::default();
    let padding = Pixel::from_straight(Rgba { green: 177, ..BLUE });
    let mut older = [padding; STRIDE * EXTENT.height as usize];
    let initial = journal.plan(EXTENT, 0, scene.take_damage())?;
    paint(
        &mut scene,
        card,
        initial.repaint().expect("unknown buffer is fully repaired"),
        &mut older,
    )?;
    initial.confirm(); // The simulated submit succeeded.

    scene.set_bounds(card, badge(4))?;
    let unsent = scene.take_damage().unwrap();
    let mut abandoned = older;
    {
        let plan = journal.plan(EXTENT, 1, Some(unsent))?;
        paint(&mut scene, card, plan.repaint().unwrap(), &mut abandoned)?;
        // Simulate a failed submit: drop the plan and keep the accumulated damage.
    }
    assert_ne!(older, abandoned);
    assert_eq!(journal.plan(EXTENT, 2, None)?.repaint(), Some(viewport));

    // Move partially outside the viewport. Keep the source geometry unclipped
    // so the clipped badge does not redistribute its border texels.
    scene.set_bounds(card, badge(9))?;
    let change = unsent.union(scene.take_damage().unwrap());
    let mut latest = older;
    let retry = journal.plan(EXTENT, 1, Some(change))?;
    paint(&mut scene, card, retry.repaint().unwrap(), &mut latest)?;
    retry.confirm();
    let scanline = &latest[STRIDE..STRIDE * 2];
    assert_eq!(scanline[1], Pixel::from_straight(BLUE));
    assert_eq!(scanline[9].rgba(), [20, 0, 200, 255]);
    assert_eq!(scanline[11].rgba(), [100, 0, 200, 255]);
    assert_eq!(scanline[12..], [padding; 2]);

    let catch_up = journal.plan(EXTENT, 2, None)?;
    assert_eq!(catch_up.repaint(), Some(change));
    paint(&mut scene, card, catch_up.repaint().unwrap(), &mut older)?;
    catch_up.confirm();
    assert_eq!(older, latest);

    journal.invalidate(); // the host lost its prior buffers
    assert_eq!(journal.plan(EXTENT, 1, None)?.repaint(), Some(viewport));
    assert!(matches!(
        Canvas::new(&mut older, EXTENT, STRIDE / 2),
        Err(RasterError::StrideTooSmall { .. })
    ));
    assert_eq!(
        ExtentPx {
            width: u32::MAX,
            height: 1
        }
        .bounds(),
        Err(RasterError::ExtentTooLarge)
    );
    Ok(())
}

#[test]
fn repairs_a_reused_buffer_after_an_abandoned_submit() {
    main().unwrap();
}
