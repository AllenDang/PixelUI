use super::*;
use crate::{
    raster::{Canvas, Pixel, Rgb},
    scene::{NodeSpec, Rgba, Scene},
};

fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RectPx {
    RectPx {
        left,
        top,
        right,
        bottom,
    }
}

#[test]
fn failed_submission_does_not_age_any_buffers() {
    let extent = ExtentPx {
        width: 10,
        height: 10,
    };
    let dirty = rect(1, 1, 2, 2);
    let mut journal = DamageJournal::default();
    journal.plan(extent, 0, None).unwrap().confirm();
    {
        let unsubmitted = journal.plan(extent, 1, Some(dirty)).unwrap();
        assert_eq!(unsubmitted.repaint(), Some(dirty));
    }
    assert_eq!(journal.plan(extent, 1, None).unwrap().repaint(), None);
    assert_eq!(
        journal.plan(extent, 2, None).unwrap().repaint(),
        Some(rect(0, 0, 10, 10))
    );
    journal.plan(extent, 1, Some(dirty)).unwrap().confirm();
    assert_eq!(
        journal.plan(extent, 2, None).unwrap().repaint(),
        Some(dirty)
    );
}

#[test]
fn bounded_history_handles_age_edges_resize_and_surface_loss() {
    let extent = ExtentPx {
        width: 8,
        height: 5,
    };
    let dirty = rect(1, 1, 2, 2);
    let full = rect(0, 0, 8, 5);
    let mut journal = DamageJournal::default();
    for _ in 0..HISTORY + 3 {
        journal.plan(extent, 0, Some(dirty)).unwrap().confirm();
    }
    assert_eq!(journal.plan(extent, 0, None).unwrap().repaint(), Some(full));
    assert_eq!(journal.plan(extent, 1, None).unwrap().repaint(), None);
    assert_eq!(
        journal
            .plan(extent, (HISTORY + 1) as u8, None)
            .unwrap()
            .repaint(),
        Some(dirty)
    );
    assert_eq!(
        journal
            .plan(extent, (HISTORY + 2) as u8, None)
            .unwrap()
            .repaint(),
        Some(full)
    );
    assert_eq!(
        journal.plan(extent, 255, None).unwrap().repaint(),
        Some(full)
    );
    let smaller = ExtentPx {
        width: 2,
        height: 3,
    };
    let frame = journal.plan(smaller, 1, None).unwrap();
    assert_eq!(frame.repaint(), Some(rect(0, 0, 2, 3)));
    frame.confirm();
    assert_eq!(
        journal
            .plan(smaller, 1, Some(rect(2, 0, 4, 5)))
            .unwrap()
            .repaint(),
        None
    );
    assert_eq!(
        journal.plan(smaller, 2, None).unwrap().repaint(),
        Some(rect(0, 0, 2, 3))
    );
    journal.invalidate();
    assert_eq!(
        journal.plan(smaller, 1, None).unwrap().repaint(),
        Some(rect(0, 0, 2, 3))
    );
    assert_eq!(
        journal
            .plan(
                ExtentPx {
                    width: 0,
                    height: 4
                },
                1,
                None
            )
            .unwrap()
            .repaint(),
        None
    );
}

#[test]
fn recycled_native_word_buffers_match_full_alpha_renders() {
    const EXTENT: ExtentPx = ExtentPx {
        width: 12,
        height: 8,
    };
    const PIXELS: usize = 96;
    const PADDED: usize = 15;
    const BACKGROUND: Rgb = Rgb {
        red: 6,
        green: 8,
        blue: 9,
    };
    fn draw(scene: &mut Scene, canvas: &mut Canvas<'_>, area: RectPx) {
        for cmd in scene.paint_commands() {
            if let Some(bounds) = cmd.bounds.intersect(area) {
                canvas.fill(bounds, cmd.color);
            }
        }
    }
    fn paint(scene: &mut Scene, words: &mut [u32; PIXELS], area: RectPx) {
        let mut pixels = [Pixel::TRANSPARENT; PIXELS];
        let mut canvas = Canvas::new(&mut pixels, EXTENT, 12).unwrap();
        draw(scene, &mut canvas, area);
        canvas.write_xrgb(area, BACKGROUND, words, 12).unwrap();
    }
    let full = rect(0, 0, 12, 8);
    let mut scene = Scene::new(full).unwrap();
    let node = scene
        .insert(NodeSpec {
            parent: None,
            bounds: rect(2, 2, 5, 5),
            fill: Rgba {
                red: 80,
                green: 155,
                blue: 233,
                alpha: 140,
            },
            visible: true,
            hit_testable: true,
            focusable: false,
        })
        .unwrap();
    let mut journal = DamageJournal::default();
    let mut buffers = [[u32::MAX; PIXELS]; 3];
    let mut bgra = [[0xdead_beef; PADDED * 8]; 3];
    let mut last = [None; 3];
    for (frame, buffer) in [0, 1, 0, 2, 1, 1, 0, 1, 2, 2, 1, 0].into_iter().enumerate() {
        scene.set_visible(node, frame % 4 != 1).unwrap();
        scene
            .set_bounds(node, rect(frame as i32 - 2, 2, frame as i32 + 1, 5))
            .unwrap();
        let change = scene.take_damage();
        let age = last[buffer].map_or(0, |previous| (frame - previous) as u8);
        let plan = journal.plan(EXTENT, age, change).unwrap();
        if let Some(area) = plan.repaint() {
            paint(&mut scene, &mut buffers[buffer], area);
            let mut canvas =
                Canvas::new_native_region(&mut bgra[buffer], EXTENT, PADDED, area).unwrap();
            draw(&mut scene, &mut canvas, area);
            canvas.finish_native_bgra(BACKGROUND);
        }
        let mut expected = [0; PIXELS];
        paint(&mut scene, &mut expected, full);
        assert_eq!(buffers[buffer], expected, "frame {frame}, age {age}");
        for (row, expected) in bgra[buffer]
            .chunks_exact(PADDED)
            .zip(expected.chunks_exact(12))
        {
            assert!(
                row[..12]
                    .iter()
                    .zip(expected)
                    .all(|(&word, &xrgb)| word == xrgb | 0xff00_0000)
            );
            assert_eq!(&row[12..], &[0xdead_beef; PADDED - 12]);
        }
        plan.confirm();
        last[buffer] = Some(frame);
    }
}
