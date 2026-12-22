use super::*;

const CATEGORIES: [&str; 5] = ["Inputs", "Data", "Interface", "Canvas", "Desktop"];
const WORKSPACES: [(&str, Option<&str>); 10] = [
    ("Inputs", Some("Controls")),
    ("Inputs", Some("Text & Forms")),
    ("Data", Some("Tables & Trees")),
    ("Data", Some("Tiles & Scroll")),
    ("Interface", Some("Tabs & Pages")),
    ("Interface", Some("Menus")),
    ("Interface", Some("Layout")),
    ("Interface", Some("Patterns")),
    ("Canvas", None),
    ("Desktop", None),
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
            let category_row = app.bounds("Inputs").y0;
            for category in CATEGORIES {
                assert_eq!(
                    app.bounds(category).y0,
                    category_row,
                    "at {width}×{height} {dpi}"
                );
            }
            for (category, workspace) in WORKSPACES {
                app.click(Role::Tab, category);
                if let Some(tab) = workspace {
                    app.click(Role::Tab, tab);
                }
                let tab = workspace.unwrap_or(category);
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
                    "Text & Forms" => {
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
                    "Tables & Trees" => {
                        let table = dimensions("Table", 180., 125.);
                        let last = dimensions("Group", 56., 22.);
                        assert!(table.x1 - last.x1 <= 8. * scale);
                        dimensions("Select a row to inspect", 150., 26.);
                    }
                    "Tabs & Pages" => {
                        dimensions("Open details", 130., 27.);
                    }
                    "Tiles & Scroll" => {
                        dimensions("Tile 0000", 75., 43.);
                        dimensions("2D scroll · Drag bars", 150., 18.);
                    }
                    "Canvas" => {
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
                    "Menus" => {
                        dimensions("Commands…", 97., 26.);
                        assert!(!nodes.iter().any(|n| n.label() == Some("Open…")));
                        dimensions("Workspace", 96., 26.);
                        dimensions("View", 58., 26.);
                    }
                    "Desktop" => {
                        dimensions("Open…", 85., 28.);
                        dimensions("Save as…", 85., 28.);
                        assert!(!nodes.iter().any(|n| n.label() == Some("Commands…")));
                    }
                    "Layout" => {
                        dimensions("Resize to wrap · Drag the divider", 390., 21.);
                        dimensions("Show front layer", 150., 24.);
                        dimensions("Pane divider", 17., 30.);
                    }
                    "Patterns" => {
                        dimensions("Asset Workspace", 300., 15.);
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
    app.click(Role::Tab, "Inputs");
    app.send(Input::PointerLeft);
    app.press(Key::Tab(FocusDirection::Forward));
    let tree = app.frame.accessibility_tree().unwrap();
    let focused = tree
        .nodes
        .iter()
        .find(|(id, _)| *id == tree.focus)
        .map(|(_, node)| node);
    assert_eq!(focused.and_then(Node::label), Some("Data"));
    assert!(tree.nodes.iter().any(|(_, n)| n.role() == Role::Tab
        && n.label() == Some("Inputs")
        && n.is_selected() == Some(true)));
    app.capture("states-selected-and-focused");
    app.press(Key::Enter);
    assert!(app.has("Data Table"));
    app.click(Role::Tab, "Inputs");
    app.click(Role::Tab, "Controls");
    app.press(Key::Tab(FocusDirection::Forward));
    assert!(app.has("Date & Time Pickers"));
    app.press(Key::Enter);
    assert!(app.has("Text Editing & IME") && !app.has("Date & Time Pickers"));
}

#[test]
fn accessibility_actions_keep_category_and_workspace_selection_in_sync() {
    use accesskit::{Action, ActionRequest, TreeId};

    let mut app = Gallery::new();
    let select = |app: &mut Gallery, name| {
        let tree = app.frame.accessibility_tree().unwrap();
        let (id, _) = tree
            .nodes
            .into_iter()
            .find(|(_, node)| node.role() == Role::Tab && node.label() == Some(name))
            .unwrap();
        app.frame.accessibility_action(ActionRequest {
            action: Action::Click,
            target_node: id,
            target_tree: TreeId::ROOT,
            data: None,
        });
        app.dispatch_pending(None);
        assert!(app.nodes().iter().any(|node| node.role() == Role::Tab
            && node.label() == Some(name)
            && node.is_selected() == Some(true)));
    };
    assert!(!app.has("Tiles & Scroll"));
    select(&mut app, "Data");
    assert!(app.has("Data Table") && !app.has("Text & Forms"));
    select(&mut app, "Tiles & Scroll");
    assert!(app.has("Tile Grid & 2D Scroll") && !app.has("Data Table"));
    select(&mut app, "Interface");
    assert!(app.has("Tabs & Pages") && !app.has("Tiles & Scroll"));
    select(&mut app, "Data");
    assert!(app.has("Tile Grid & 2D Scroll") && !app.has("Data Table"));
}
