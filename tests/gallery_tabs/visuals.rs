use super::*;

const PAGES: [&str; 8] = [
    "Controls",
    "Text",
    "Data",
    "Navigation",
    "Drawing",
    "Desktop",
    "Layout",
    "Components",
];

#[test]
fn three_viewports_and_dpi_scales_keep_primary_work_reachable() {
    let capture = std::env::var_os("PIXELUI_GALLERY_CAPTURE").is_some();
    for (width, height) in [(426, 350), (826, 475), (1120, 680)] {
        for (scale, dpi) in [(1_f64, "1x"), (1.25, "125x"), (2., "2x")] {
            let mut app = Gallery::new();
            app.frame
                .resize(
                    ExtentPx {
                        width: (f64::from(width) * scale).round() as u32,
                        height: (f64::from(height) * scale).round() as u32,
                    },
                    scale,
                )
                .unwrap();
            for tab in PAGES {
                app.click(Role::Tab, tab);
                app.send(Input::PointerLeft);
                let nodes = app.nodes();
                assert!(nodes.iter().any(|n| n.role() == Role::Tab
                    && n.label() == Some(tab)
                    && n.is_selected() == Some(true)));
                let mut dimensions = |name: &str, w: f64, h: f64| {
                    let b = app.bounds(name);
                    assert!(
                        b.width() + 1. >= w * scale && b.height() + 1. >= h * scale,
                        "{tab} {width}×{height} {dpi}: {name:?} = {b:?}"
                    );
                    b
                };
                match tab {
                    "Controls" => {
                        dimensions("Amount", 100., 24.);
                        dimensions("Date", 140., 26.);
                        dimensions("Time", 140., 26.);
                        assert!(
                            !nodes
                                .iter()
                                .any(|node| matches!(node.label(), Some("Next" | "Hr" | "Min")))
                        );
                    }
                    "Text" => {
                        let picks = dimensions("Searchable picks", 100., 16.);
                        let palette = dimensions("Command palette", 42., 18.);
                        assert!(picks.x1 <= palette.x0);
                        let single = dimensions("Brush preset", 60., 24.);
                        let multiple = dimensions("Asset tags", 60., 24.);
                        assert!(picks.y1 <= single.y0 && single.y0 == multiple.y0);
                        assert!(single.y1 <= dimensions("Search · Down for options", 125., 18.).y0);
                        dimensions("Password (no copy)", 120., 19.);
                        dimensions("Password", 130., 28.);
                        dimensions("Clear query", 130., 24.);
                    }
                    "Data" => {
                        let table = dimensions("Table", 180., 125.);
                        let last = dimensions("Group", 56., 22.);
                        assert!(table.x1 - last.x1 <= 8. * scale);
                        dimensions("Select a row to inspect", 150., 26.);
                    }
                    "Navigation" => {
                        dimensions("Open details", 130., 27.);
                        dimensions("Tile 0000", 75., 43.);
                        dimensions("2D scroll · Drag bars", 150., 18.);
                    }
                    "Drawing" => {
                        dimensions("Color", 140., 26.);
                        dimensions("Click to pick color", 120., 20.);
                        assert!(
                            !nodes
                                .iter()
                                .any(|node| matches!(node.label(), Some("Hex" | "Hue" | "Apply")))
                        );
                        dimensions("Pixel canvas", 115., 130.);
                        dimensions("MENU  >", 95., 26.);
                    }
                    "Desktop" => {
                        dimensions("Commands…", 97., 26.);
                        dimensions("Open…", 85., 28.);
                        dimensions("Save as…", 85., 28.);
                        dimensions("Workspace", 96., 26.);
                        dimensions("View", 58., 26.);
                    }
                    "Layout" => {
                        dimensions("Resize to wrap · Drag the divider", 390., 21.);
                        dimensions("Show front layer", 150., 24.);
                        dimensions("Pane divider", 17., 30.);
                    }
                    "Components" => {
                        dimensions("RETAINED COMPOSITES", 300., 15.);
                        dimensions("Asset details", 300., 24.);
                    }
                    _ => unreachable!(),
                }
                if capture {
                    app.capture(&format!(
                        "matrix-{width}x{height}-{dpi}-{}",
                        tab.to_ascii_lowercase()
                    ));
                }
            }
        }
    }
}

#[test]
fn keyboard_focus_does_not_move_selection_until_activation() {
    let mut app = Gallery::new();
    app.click(Role::Tab, "Controls");
    app.send(Input::PointerLeft);
    app.press(Key::Tab(FocusDirection::Forward));
    let tree = app.frame.accessibility_tree().unwrap();
    let focused = tree
        .nodes
        .iter()
        .find(|(id, _)| *id == tree.focus)
        .map(|(_, node)| node);
    assert_eq!(focused.and_then(Node::label), Some("Text"));
    assert!(tree.nodes.iter().any(|(_, n)| n.role() == Role::Tab
        && n.label() == Some("Controls")
        && n.is_selected() == Some(true)));
    app.capture("states-selected-and-focused");
    app.press(Key::Enter);
    assert!(app.has("TEXT & COMPOSITION"));
}
