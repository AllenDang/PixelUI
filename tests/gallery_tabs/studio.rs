use super::*;
use pixelui::input::Shortcut;

const WIDTH: usize = gallery::workspace::STUDIO_WINDOW_SIZE[0] as usize;
const GREEN: u32 = 0xa4ff34;
const YELLOW: u32 = 0xfff430;
const GRID: u32 = 0x707575;

fn ink(frame: &[u32], width: usize, x: usize, y: usize) -> u32 {
    frame[y * width + x] & 0xff_ffff
}

fn accent_count(frame: &[u32], color: u32) -> usize {
    frame
        .iter()
        .filter(|pixel| **pixel & 0xff_ffff == color)
        .count()
}

fn assert_budget(frame: &[u32]) {
    let saturated = frame
        .iter()
        .filter(|pixel| {
            let [_, r, g, b] = pixel.to_be_bytes();
            let channels = [r, g, b];
            channels.iter().max().unwrap() - channels.iter().min().unwrap() > 64
        })
        .count();
    assert!(
        saturated * 20 <= frame.len(),
        "{saturated} vivid pixels of {}",
        frame.len()
    );
}

fn app() -> Gallery {
    Gallery::new()
}

fn pixels(app: &mut Gallery, width: usize) -> Vec<u32> {
    let mut pixels = Vec::new();
    app.frame
        .submit(None, |extent, frame, _| {
            assert_eq!(extent.width as usize, width);
            pixels.extend_from_slice(frame);
            Ok(())
        })
        .unwrap();
    assert!(
        !pixels.is_empty(),
        "the interaction must submit changed pixels"
    );
    pixels
}

#[test]
fn studio_text_matches_the_reference_numeric_and_mini_masks() {
    // These are the reference screenshot strings `100%` and `Pixel` reduced
    // from their 2× raster to one character per source dot. No screenshot is required in CI.
    let number = [
        ".#..##...##........",
        "##.#..#.#..#.##..#.",
        ".#.#..#.#..#.##.#..",
        ".#.#..#.#..#...#...",
        ".#.#..#.#..#..#.##.",
        ".#..##...##..#..##.",
        "...................",
    ];
    let mini = [
        "###.#.........#.",
        "#.#...#.#.###.#.",
        "#.#.#.#.#.#.#.#.",
        "###.#..#..#...#.",
        "#...#.#.#.###.#.",
    ];
    let [width, height] = gallery::workspace::STUDIO_WINDOW_SIZE;
    let mut studio = app();
    for (dpi, dot) in [(1, 2), (2, 3)] {
        let extent = ExtentPx {
            width: width * dpi,
            height: height * dpi,
        };
        studio.frame.resize(extent, f64::from(dpi)).unwrap();
        let zoom = studio.bounds("Reset zoom");
        let check = studio.bounds("Pixel grid (4×+)");
        let frame = pixels(&mut studio, extent.width as usize);
        let top = |b: accesskit::Rect, rows: usize| {
            b.y0 as usize + (b.height() as usize - rows * dot) / 2
        };
        let center_x = zoom.x0 as usize + (zoom.width() as usize - number[0].len() * dot) / 2;
        // Text follows 7 logical px padding, the 9-dot checkbox, and a 3 px gap.
        let check_x = check.x0 as usize + if dpi == 1 { 24 } else { 47 };
        for (shape, left, top) in [
            (&number[..], center_x, top(zoom, number.len())),
            (&mini[..], check_x, top(check, mini.len())),
        ] {
            for (row, bits) in shape.iter().enumerate() {
                for (col, bit) in bits.bytes().enumerate() {
                    let wanted = if bit == b'#' { 0 } else { 0xc6_c6c6 };
                    for dy in 0..dot {
                        for dx in 0..dot {
                            let (x, y) = (left + col * dot + dx, top + row * dot + dy);
                            assert_eq!(
                                ink(&frame, extent.width as usize, x, y),
                                wanted,
                                "glyph dot ({col}, {row}), device scale {dpi}"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn studio_chrome_has_the_reference_order_and_repaints_menu_inversion() {
    let mut app = app();
    let labels = [
        "Apple menu",
        "File",
        "Edit",
        "Mode",
        "Image",
        "Select",
        "Window",
    ];
    let positions: Vec<_> = labels.iter().map(|label| app.bounds(label)).collect();
    assert!(positions.windows(2).all(|p| p[0].x1 == p[1].x0));
    let top = positions[0].y0 as usize;
    assert!(
        positions
            .iter()
            .all(|p| p.y0 == top as f64 && p.height() == 29.)
    );
    assert!(app.bounds("Studio").y1 < top as f64);
    assert_eq!(positions[1].width(), 56.); // The original 37px File heading, enlarged 1.5×.
    let file_x = positions[1].x0 as usize + 3;
    let edit_x = positions[2].x0 as usize + 3;
    let at = |frame: &[u32], x, y| ink(frame, WIDTH, x, top + y);
    let image = pixels(&mut app, WIDTH);
    for color in [0xd7dcde, 0xe0ded6, 0xd6ded8] {
        assert!(accent_count(&image, color) > 1000, "neutral #{color:06x}");
    }
    assert_eq!(accent_count(&image, GREEN), 0);
    assert_eq!(accent_count(&image, YELLOW), 0);
    assert_budget(&image);
    assert_eq!(at(&image, 600, 29), 0);
    assert_ne!(at(&image, 0, 36), at(&image, 1, 36));
    let studio_left = positions[0].x0 as usize;
    assert_ne!(at(&image, studio_left, 36), at(&image, studio_left + 1, 36));
    assert_eq!(at(&image, 600, 28), 0xff_ffff);
    assert!(app.bounds("Pencil").x1 < app.bounds("Document canvas").x0);

    app.click(Role::Button, "File");
    assert!(app.has("Revert"));
    let frame = pixels(&mut app, WIDTH);
    assert_eq!(at(&frame, file_x, 1), 0);
    assert_budget(&frame);
    app.press(Key::Right);
    assert!(app.has("Clear"));
    let image = pixels(&mut app, WIDTH);
    assert_eq!(at(&image, file_x, 1), 0xff_ffff);
    assert_eq!(at(&image, edit_x, 1), 0);
    app.press(Key::Escape);
    assert!(!app.has("Clear"));
    let frame = pixels(&mut app, WIDTH);
    assert_eq!(at(&frame, edit_x, 0), 0xff_ffff);
    assert_eq!(at(&frame, edit_x, 1), GREEN);
}

#[test]
fn studio_buttons_have_depth_and_only_the_focused_border_turns_green() {
    let mut app = app();
    let bounds = app.bounds("New image");
    assert_eq!((bounds.width(), bounds.height()), (126., 39.));
    let (x, y, bottom) = (bounds.x0 as usize, bounds.y0 as usize, bounds.y1 as usize);
    let at = |frame: &[u32], dx, sy| ink(frame, WIDTH, x + dx, sy);
    let raised = pixels(&mut app, WIDTH);
    assert_eq!(at(&raised, 6, y), 0);
    assert_eq!(at(&raised, 6, y + 1), 0xff_ffff);
    assert_eq!(at(&raised, 6, y + 4), 0xc6_c6c6);
    assert_eq!(at(&raised, 6, bottom - 2), 0);
    assert_eq!(at(&raised, 6, bottom - 1), 0x69_6561);

    let press = PointPx {
        x: (x + 20) as i32,
        y: (y + 8) as i32,
    };
    app.send(Input::PointerMoved { position: press });
    app.send(Input::PointerButton {
        button: PointerButton::Primary,
        phase: Phase::Pressed,
    });
    let down = pixels(&mut app, WIDTH);
    assert_eq!(at(&down, 6, y + 1), GREEN);
    assert_eq!(at(&down, 6, y + 4), 0xabb5bb);
    assert_focus_only(&down, bounds);
    app.send(Input::PointerButton {
        button: PointerButton::Primary,
        phase: Phase::Released,
    });

    app.click(Role::Button, "Pencil");
    let pencil = app.bounds("Pencil");
    assert_eq!((pencil.width(), pencil.height()), (38., 33.));
    assert_focus_only(&pixels(&mut app, WIDTH), pencil);
    app.click(Role::Button, "Navigator preview");
    let navigator = app.bounds("Navigator preview");
    assert_focus_only(&pixels(&mut app, WIDTH), navigator);
}

fn assert_focus_only(frame: &[u32], bounds: accesskit::Rect) {
    let (left, right) = (bounds.x0 as usize + 1, bounds.x1 as usize - 2);
    let (top, bottom) = (bounds.y0 as usize + 1, bounds.y1 as usize - 2);
    assert_eq!(
        accent_count(frame, GREEN),
        2 * (right - left + bottom - top)
    );
    for (i, pixel) in frame
        .iter()
        .enumerate()
        .filter(|(_, word)| *word & 0xff_ffff == GREEN)
    {
        let (x, y) = (i % WIDTH, i / WIDTH);
        assert!(
            (x == left || x == right) && (top..=bottom).contains(&y)
                || (y == top || y == bottom) && (left..=right).contains(&x),
            "#{pixel:06x} escaped the focus border at {x},{y}"
        );
    }
    assert_budget(frame);
}

#[test]
fn capture_studio_reference_frames() {
    if std::env::var_os("PIXELUI_GALLERY_CAPTURE").is_some() {
        let mut app = app();
        app.capture("bitmap-studio");
        app.click(Role::Button, "File");
        app.capture("studio-file-menu");
        app.press(Key::Escape);
        app.click(Role::Button, "Pencil");
        app.capture("studio-focus");
        let canvas = app.bounds("Document canvas");
        // Draw white on the sample's black margin to expose the warning state.
        app.click(Role::RadioButton, "White");
        app.click_at(PointPx {
            x: ((canvas.x0 + canvas.x1) / 2.) as i32 - 198,
            y: ((canvas.y0 + canvas.y1) / 2.) as i32 - 128,
        });
        app.click(Role::Button, "Close document");
        app.capture("studio-discard");
    }
}

#[test]
fn studio_drawing_scroll_and_commands_mutate_the_retained_document() {
    let mut app = app();
    app.click(Role::Button, "File");
    app.click(Role::MenuItem, "New…       ⌘N");
    assert!(app.has("Untitled (1:1)"));
    let viewport = app.bounds("Document canvas");
    let p = PointPx {
        x: ((viewport.x0 + viewport.x1) / 2.) as i32,
        y: ((viewport.y0 + viewport.y1) / 2.) as i32,
    };
    let at = |frame: &[u32], x: i32| ink(frame, WIDTH, x as usize, p.y as usize);
    assert_eq!(at(&pixels(&mut app, WIDTH), p.x), 0xff_ffff);
    app.click(Role::Button, "Pencil");
    app.send(Input::PointerMoved { position: p });
    app.send(Input::PointerButton {
        button: PointerButton::Primary,
        phase: Phase::Pressed,
    });
    app.send(Input::PointerMoved {
        position: PointPx { x: p.x + 8, ..p },
    });
    app.send(Input::PointerButton {
        button: PointerButton::Primary,
        phase: Phase::Released,
    });
    let frame = pixels(&mut app, WIDTH);
    assert!((p.x..=p.x + 8).all(|x| at(&frame, x) == 0));
    app.click(Role::Button, "Edit");
    app.click(Role::MenuItem, "Undo          ⌘Z");
    assert_eq!(at(&pixels(&mut app, WIDTH), p.x + 4), 0xff_ffff);
    app.click(Role::Button, "Image");
    app.click(Role::MenuItem, "Map          ▸");
    app.click(Role::MenuItem, "Invert");
    assert_eq!(at(&pixels(&mut app, WIDTH), p.x + 4), 0);

    app.click(Role::Button, "Window");
    app.click(Role::MenuItem, "Zoom In        ⌘+");
    assert!(app.has("Untitled (2:1)"));
    app.click(Role::Button, "Actual size");
    assert!(app.has("Untitled (1:1)"));
    app.click(Role::Button, "Window");
    app.click(Role::MenuItem, "Hide Palette");
    assert!(!app.has("Pencil"));
    app.click(Role::Button, "Window");
    app.click(Role::MenuItem, "Show Palette");
    assert!(app.has("Pencil"));
    app.click(Role::Button, "Close document");
    assert!(app.has("Discard changes and close the image?"));
    app.click(Role::Button, "Discard");
    assert!(!app.has("Document canvas"));
    app.click(Role::Button, "File");
    app.click(Role::MenuItem, "Revert");
    assert!(app.has("Lantern (1:1)"));
    let before_scroll = pixels(&mut app, WIDTH);
    app.click(Role::Button, "Scroll right");
    let after_scroll = pixels(&mut app, WIDTH);
    assert!(canvas_changed(&before_scroll, &after_scroll, viewport));
}

fn canvas_changed(first: &[u32], second: &[u32], viewport: accesskit::Rect) -> bool {
    (viewport.y0 as usize..viewport.y1 as usize).any(|y| {
        let scan = y * WIDTH + viewport.x0 as usize..y * WIDTH + viewport.x1 as usize;
        first[scan.clone()] != second[scan]
    })
}

#[test]
fn compact_studio_routes_undo_and_discard_without_spending_the_color_budget() {
    let mut app = app();
    let width = 816;
    app.frame
        .resize(ExtentPx { width, height: 680 }, 1.)
        .unwrap();
    let zoom = app.bounds("Zoom in");
    let viewport = app.bounds("Document canvas");
    assert!(viewport.x1 <= zoom.x0);
    app.press(Key::Command(Shortcut::new('n', false).unwrap()));
    assert!(app.has("Untitled (1:1)"));
    let p = PointPx {
        x: ((viewport.x0 + viewport.x1) / 2.) as i32,
        y: ((viewport.y0 + viewport.y1) / 2.) as i32,
    };
    app.click(Role::Button, "Pencil");
    app.click_at(p);
    let changed = pixels(&mut app, width as usize);
    let at_point = |frame: &[u32]| ink(frame, width as usize, p.x as usize, p.y as usize);
    assert_eq!(at_point(&changed), 0);
    assert!(app.has("Unsaved changes"));
    assert!(accent_count(&changed, YELLOW) > 0);
    assert_budget(&changed);

    app.click(Role::Button, "New image");
    assert!(app.has("Discard changes and start a new image?"));
    let dialog = pixels(&mut app, width as usize);
    assert!(accent_count(&dialog, YELLOW) > accent_count(&changed, YELLOW));
    assert_budget(&dialog);
    app.press(Key::Escape);
    assert!(app.has("Unsaved changes"));
    assert_eq!(at_point(&pixels(&mut app, width as usize)), 0);

    app.click(Role::Button, "Undo / Redo");
    let undone = pixels(&mut app, width as usize);
    assert_eq!(at_point(&undone), 0xff_ffff);
    assert_eq!(accent_count(&undone, YELLOW), 0);
    app.click(Role::Button, "Undo / Redo");
    assert_eq!(at_point(&pixels(&mut app, width as usize)), 0);
    app.click(Role::Button, "New image");
    app.click(Role::Button, "Discard");
    assert!(app.has("Ready"));
    assert_eq!(at_point(&pixels(&mut app, width as usize)), 0xff_ffff);
}

#[test]
fn inspector_controls_edit_the_view_and_brush_without_touching_the_thumbnail_for_zoom() {
    let mut app = app();
    let viewport = app.bounds("Document canvas");
    let preview = app.bounds("Navigator preview");
    let point = PointPx {
        x: ((viewport.x0 + viewport.x1) / 2.) as i32,
        y: ((viewport.y0 + viewport.y1) / 2.) as i32,
    };
    let p = |frame: &[u32], x: i32, y: i32| ink(frame, WIDTH, x as usize, y as usize);
    let nav_pixel = |frame: &[u32]| p(frame, preview.x0 as i32 + 10, preview.y0 as i32 + 10);
    assert_eq!(nav_pixel(&pixels(&mut app, WIDTH)), 0);

    app.click(Role::Button, "Zoom in");
    app.click(Role::Button, "Zoom in");
    assert!(app.has("Lantern (4:1)"));
    let zoomed = pixels(&mut app, WIDTH);
    assert_eq!(nav_pixel(&zoomed), 0);
    assert_eq!(accent_count(&zoomed, GRID), 0);
    app.click(Role::CheckBox, "Pixel grid (4×+)");
    let with_grid = pixels(&mut app, WIDTH);
    assert!(accent_count(&with_grid, GRID) > 1000);
    assert_eq!(nav_pixel(&with_grid), 0);
    app.click_at(PointPx {
        x: preview.x0 as i32 + 12,
        y: preview.y0 as i32 + 12,
    });
    let panned = pixels(&mut app, WIDTH);
    assert!(canvas_changed(&with_grid, &panned, viewport));
    assert!(app.has("Ready"));

    app.click(Role::Button, "New image");
    app.click(Role::Button, "Paintbrush");
    let brush = app.bounds("Brush size in pixels");
    app.click_at(PointPx {
        // This point is inside the new 36px button but beyond the old 24px hit target.
        x: brush.x1 as i32 - 31,
        y: ((brush.y0 + brush.y1) / 2.) as i32,
    });
    assert!(app.nodes().iter().any(
        |node| node.label() == Some("Brush size in pixels") && node.numeric_value() == Some(5.)
    ));
    app.click_at(point);
    let painted = pixels(&mut app, WIDTH);
    assert_eq!(nav_pixel(&painted), 0xff_ffff);
    assert!((-2..=2).all(|x| p(&painted, point.x + x, point.y) == 0));
    assert_eq!(p(&painted, point.x + 3, point.y), 0xff_ffff);
    app.click(Role::RadioButton, "White");
    app.click_at(point);
    assert_eq!(p(&pixels(&mut app, WIDTH), point.x, point.y), 0xff_ffff);
}

#[test]
fn studio_dots_stay_fixed_size_when_the_document_expands_at_retina_scale() {
    let mut app = app();
    let before = app.bounds("Document canvas");
    let [w, h] = gallery::workspace::STUDIO_WINDOW_SIZE;
    for width in [w * 2, w * 2 + 296] {
        app.frame
            .resize(
                ExtentPx {
                    width,
                    height: h * 2,
                },
                2.,
            )
            .unwrap();
        let frame = pixels(&mut app, width as usize);
        assert_budget(&frame);
        let at = |x| ink(&frame, width as usize, x, 120);
        assert_eq!(at(0), at(1));
        assert_ne!(at(0), at(2));
        assert_eq!(at(2), at(3));
        let document = app.bounds("Document canvas");
        assert_eq!(document.x0, before.x0 * 2.);
        assert_eq!(
            document.width(),
            before.width() * 2. + f64::from(width - w * 2)
        );
    }
}

#[test]
fn studio_opens_in_the_only_gallery_window_and_retains_edits_across_tabs() {
    let mut app = app();
    assert!(!app.has("1990 Workspace"));
    assert!(app.has("Document canvas") && app.has("Lantern (1:1)"));
    app.click(Role::Tab, "Inputs");
    app.press(Key::Command(Shortcut::new('n', false).unwrap()));
    app.click(Role::Tab, "Studio");
    assert!(app.has("Lantern (1:1)"));
    app.click(Role::Button, "New image");
    assert!(app.has("Untitled (1:1)"));
    app.click(Role::Button, "Pencil");
    let canvas = app.bounds("Document canvas");
    app.click_at(PointPx {
        x: ((canvas.x0 + canvas.x1) / 2.) as i32,
        y: ((canvas.y0 + canvas.y1) / 2.) as i32,
    });
    assert!(app.has("Unsaved changes"));
    app.click(Role::Tab, "Inputs");
    assert!(app.has("Date & Time Pickers") && !app.has("Document canvas"));
    app.click(Role::Tab, "Studio");
    assert!(app.has("Document canvas") && app.has("Untitled (1:1)"));
    assert!(app.has("Unsaved changes"));
    assert!(!app.has("Date & Time Pickers"));
}

#[test]
fn studio_inspector_is_reachable_by_scrolling_a_narrow_gallery() {
    let mut app = app();
    app.frame
        .resize(
            ExtentPx {
                width: 426,
                height: 350,
            },
            1.,
        )
        .unwrap();
    assert!(app.has("File") && !app.has("Zoom in"));
    app.send(Input::PointerMoved {
        position: PointPx { x: 17, y: 150 },
    });
    app.send(Input::Scroll {
        delta_x_px: 900,
        delta_y_px: 900,
    });
    app.frame.submit(None, |_, _, _| Ok(())).unwrap();
    app.click(Role::Button, "Zoom in");
    app.send(Input::Scroll {
        delta_x_px: -900,
        delta_y_px: -900,
    });
    app.frame.submit(None, |_, _, _| Ok(())).unwrap();
    assert!(app.has("Lantern (2:1)"));
}
