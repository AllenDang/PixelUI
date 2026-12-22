use super::*;

#[test]
fn composites_tab_routes_navigation_disclosure_and_calendar_changes() {
    let mut app = Gallery::new();
    assert!(!app.has("Asset Workspace"));
    app.open_workspace("Interface", "Patterns");
    for label in [
        "Asset Workspace",
        "Ready",
        "Retained controls. Tab moves focus.",
        "Tab",
        "Choose a page to update the steps.",
        "Jun Park, Mia Lee, +1",
        "Ada North",
        "1. Load, current",
    ] {
        assert!(app.has(label), "missing {label}");
    }

    app.click(Role::Link, "Workspace");
    assert!(app.has("Overview"));
    app.click(Role::Button, "Page 2");
    assert!(app.has("2. Edit, current"));
    app.click(Role::Button, "Page 3");
    assert!(app.has("3. Save, current"));

    assert!(app.has("Indexed PNG"));
    app.click(Role::DisclosureTriangle, "Asset details");
    assert!(!app.has("Indexed PNG"));
    app.click(Role::DisclosureTriangle, "Asset details");
    assert!(app.has("Indexed PNG"));
    assert!(app.has("Arrow keys move between headers."));
    app.press(Key::Tab(FocusDirection::Forward));
    app.press(Key::Down);
    app.press(Key::Enter);
    assert!(!app.has("Arrow keys move between headers."));
    assert!(
        app.nodes()
            .iter()
            .any(|node| node.role() == Role::DisclosureTriangle
                && node.label() == Some("Loading preview")
                && node.is_expanded() == Some(true))
    );

    app.click(Role::RadioButton, "1");
    assert!(app.has("Range: pick two dates"));
    app.click(Role::RadioButton, "4");
    assert!(app.has("Range: 6 / 1 to 6 / 4"));
    assert!(app.has("2026-06-01 – 2026-06-04"));
    app.capture("composites-interactions");

    app.click(Role::Tab, "Inputs");
    assert!(!app.has("Move panel: Inspector"));
    app.click(Role::Tab, "Interface");
    for label in ["3. Save, current", "Indexed PNG", "Range: 6 / 1 to 6 / 4"] {
        assert!(app.has(label), "lost {label} after switching tabs");
    }
}

#[test]
fn loading_preview_animates_only_while_visible() {
    use std::time::Instant;

    let mut app = Gallery::new();
    app.open_workspace("Interface", "Patterns");
    app.send(Input::PointerLeft);
    let now = Instant::now();
    assert_eq!(app.frame.tick(now, true), (None, false));

    app.click(Role::DisclosureTriangle, "Loading preview");
    app.send(Input::PointerLeft);
    let (deadline, dirty) = app.frame.tick(now, true);
    let deadline = deadline.expect("expanded loading preview must schedule a frame");
    assert!(!dirty);
    let bounds = app.bounds("Loading assets…");
    let pixels = |app: &mut Gallery| {
        let mut pixels = Vec::new();
        app.frame
            .submit(None, |extent, words, _| {
                for y in bounds.y0 as usize..bounds.y1 as usize {
                    let row = y * extent.width as usize;
                    pixels.extend_from_slice(
                        &words[row + bounds.x0 as usize..row + bounds.x1 as usize],
                    );
                }
                Ok(())
            })
            .unwrap();
        assert!(!pixels.is_empty(), "expected loading preview frame");
        pixels
    };
    let first = pixels(&mut app);
    assert_eq!(app.frame.tick(now, true), (Some(deadline), false));
    assert!(app.frame.tick(deadline, true).1);
    assert!(first != pixels(&mut app), "spinner pixels should advance");

    app.click(Role::DisclosureTriangle, "Keyboard");
    app.send(Input::PointerLeft);
    assert!(!app.has("Loading assets…"));
    assert_eq!(app.frame.tick(deadline, true), (None, false));
}

#[test]
fn composites_inspector_moves_and_toast_announces() {
    let mut app = Gallery::new();
    app.open_workspace("Interface", "Patterns");
    app.capture("composites");
    let name = "Move panel: Inspector";
    let title = app.bounds(name);
    app.click_at(PointPx {
        x: ((title.x0 + title.x1) / 2.) as i32,
        y: ((title.y0 + title.y1) / 2.) as i32,
    });
    app.press(Key::Right);
    assert!(app.bounds(name).x0 > title.x0);
    let grip = app.bounds("Resize panel: Inspector");
    app.click_at(PointPx {
        x: ((grip.x0 + grip.x1) / 2.) as i32,
        y: ((grip.y0 + grip.y1) / 2.) as i32,
    });
    app.press(Key::Right);
    assert!(app.bounds(name).width() > title.width());
    app.click(Role::Button, "Hide inspector");
    app.capture("composites-inspector-hidden");
    assert!(!app.has(name));
    app.click(Role::Button, "Show inspector");
    app.capture("composites-inspector-moved");
    assert!(app.bounds(name).x0 > title.x0);
    app.click(Role::Button, "Show toast");
    assert!(app.frame.tick(std::time::Instant::now(), true).1);
    app.capture("composites-toast");
    assert!(
        app.nodes()
            .iter()
            .any(|node| node.role() == Role::Status && node.label() == Some("Preview ready"))
    );
}

#[test]
fn narrow_components_scroll_to_the_inline_calendar() {
    let mut app = Gallery::new();
    app.frame
        .resize(
            ExtentPx {
                width: 426,
                height: 350,
            },
            1.,
        )
        .unwrap();
    app.open_workspace("Interface", "Patterns");
    assert!(!app.has("Calendar range"));
    let pane = app.bounds("Scroll area");
    app.send(Input::PointerMoved {
        position: PointPx {
            x: pane.x0 as i32 + 25,
            y: pane.y0 as i32 + 25,
        },
    });
    app.send(Input::Scroll {
        delta_x_px: 0,
        delta_y_px: 1000,
    });
    app.capture("composites-narrow-calendar");
    app.click(Role::RadioButton, "1");
    app.click(Role::RadioButton, "4");
    assert!(app.has("2026-06-01 – 2026-06-04"));
}

#[test]
fn command_menu_bar_switches_headings_and_reuses_snap_action() {
    let mut app = Gallery::new();
    app.open_workspace("Interface", "Menus");
    app.click(Role::Button, "Workspace");
    assert!(
        app.nodes()
            .iter()
            .any(|node| node.role() == Role::MenuItem && node.label() == Some("Reset"))
    );
    app.press(Key::Right);
    app.click(Role::MenuItemCheckBox, "Snap");
    assert!(app.has("Snap ON"));
}
