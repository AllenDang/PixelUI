use super::*;

#[test]
fn category_and_workspace_switches_preserve_the_instances() {
    let mut app = Gallery::new();
    app.click(Role::Tab, "Inputs");
    app.capture("controls");
    assert_eq!(app.combo_value("Date"), "2026-12-15");
    assert!(!app.has("Next"));
    app.click(Role::ComboBox, "Date");
    assert!(app.has("2026-12"));
    app.click(Role::Button, "Next");
    assert!(app.has("2027-01"));
    app.press(Key::Escape);
    app.click(Role::Tab, "Text & Forms");
    assert!(!app.has("Values & Status"));
    app.click(Role::TextInput, "Text field");
    assert!(app.frame.type_character('界'));
    let text = app.frame.editor().unwrap().text().to_owned();
    app.click(Role::Tab, "Data");
    assert!(app.frame.editor().is_none());
    app.click(Role::Tab, "Inputs");
    assert!(app.has("Text Editing & IME"));
    app.click(Role::TextInput, "Text field");
    assert_eq!(app.frame.editor().unwrap().text(), text);

    let pages = [
        (
            "Inputs",
            Some("Controls"),
            ["Values & Status", "Date & Time Pickers"],
        ),
        (
            "Inputs",
            Some("Text & Forms"),
            ["Text Editing & IME", "Search & Forms"],
        ),
        (
            "Data",
            Some("Tables & Trees"),
            ["Data Table", "Tree & Inspector"],
        ),
        ("Canvas", None, ["Pixel Canvas & Image", "Color Mixer"]),
    ];
    for (category, workspace, cards) in pages {
        app.click(Role::Tab, category);
        if let Some(tab) = workspace {
            app.click(Role::Tab, tab);
        }
        let tab = workspace.unwrap_or(category);
        app.capture(&tab.to_ascii_lowercase());
        for (_, _, titles) in pages {
            for title in titles {
                assert_eq!(app.has(title), cards.contains(&title), "{tab}: {title}");
            }
        }
        let cards: Vec<_> = app
            .nodes()
            .iter()
            .filter_map(|n| {
                n.value()
                    .filter(|name| cards.contains(name))
                    .map(|_| n.bounds().unwrap())
            })
            .collect();
        assert_eq!(cards.len(), 2, "{tab}");
        assert_eq!(cards[0].y0, cards[1].y0, "{tab}");
        assert_eq!(cards[1].x0 - cards[0].x1, 8., "{tab}");
    }
    app.open_workspace("Inputs", "Controls");
    assert_eq!(app.combo_value("Date"), "2026-12-15");
    app.click(Role::ComboBox, "Date");
    assert!(app.has("2026-12"));
}

#[test]
fn layout_tab_reflows_and_keeps_live_split_and_layer_state() {
    let mut app = Gallery::new();
    assert!(!app.has("Flow · Wraps"));
    app.open_workspace("Interface", "Layout");
    app.capture("layout-wide");
    for title in [
        "Row · Horizontal",
        "Column · Stack",
        "Strip · Flexible center",
        "Grid · 3 columns",
        "Flow · Wraps",
        "Layer · Shared bounds",
        "Split · Adjust",
    ] {
        assert!(app.has(title));
    }
    assert_eq!(app.bounds("R1").y0, app.bounds("R3").y0);
    assert!(app.bounds("R1").x1 < app.bounds("R2").x0);
    assert_eq!(app.bounds("C1").x0, app.bounds("C3").x0);
    assert!(app.bounds("C1").y1 < app.bounds("C2").y0);
    assert_eq!(app.bounds("G1").x0, app.bounds("G4").x0);
    assert_eq!(app.bounds("G1").y0, app.bounds("G3").y0);
    assert!(app.bounds("G1").y1 < app.bounds("G4").y0);
    assert_eq!(app.bounds("F1").y0, app.bounds("F6 WIDE").y0);
    let fixed = app.bounds("FIX 1").width();
    let flex = app.bounds("FLEX").width();

    app.frame
        .resize(
            ExtentPx {
                width: 600,
                height: 478,
            },
            1.,
        )
        .unwrap();
    app.capture("layout-narrow");
    assert_eq!(app.bounds("FIX 1").width(), fixed);
    assert_eq!(app.bounds("FIX 2").width(), fixed);
    assert!(app.bounds("FLEX").width() < flex);
    assert_eq!(app.bounds("G1").x0, app.bounds("G4").x0);
    assert!(app.bounds("F1").y1 < app.bounds("F6 WIDE").y0);

    assert_eq!(app.bounds("FRONT"), app.bounds("BACK"));
    app.click(Role::Switch, "Show front layer");
    assert!(!app.has("FRONT") && app.has("BACK"));
    let pane = app.bounds("LEFT PANE");
    let divider = app.bounds("Pane divider");
    let x = ((divider.x0 + divider.x1) / 2.) as i32;
    let y = ((divider.y0 + divider.y1) / 2.) as i32;
    app.send(Input::PointerMoved {
        position: PointPx { x, y },
    });
    app.send(Input::PointerButton {
        button: PointerButton::Primary,
        phase: Phase::Pressed,
    });
    app.send(Input::PointerMoved {
        position: PointPx { x: x + 24, y },
    });
    app.send(Input::PointerButton {
        button: PointerButton::Primary,
        phase: Phase::Released,
    });
    app.capture("layout-interactions");
    let dragged = app.bounds("LEFT PANE");
    assert!(dragged.width() > pane.width());

    app.click(Role::Tab, "Canvas");
    assert!(!app.has("LEFT PANE"));
    app.click(Role::Tab, "Interface");
    assert_eq!(app.bounds("LEFT PANE"), dragged);
    assert!(!app.has("FRONT"));
    app.frame
        .resize(
            ExtentPx {
                width: 426,
                height: 350,
            },
            1.,
        )
        .unwrap();
    assert!(app.bounds("Show front layer").height() >= 24.);
    assert!(app.bounds("Pane divider").height() >= 32.);
    app.capture("layout-compact");
}

#[test]
fn interface_shares_one_menu_across_primary_click_keyboard_and_context_click() {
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
    app.open_workspace("Interface", "Menus");
    assert!(!app.has("Open…"));
    assert!(!app.has("RIGHT-CLICK FOR COMMANDS"));
    app.capture("desktop-compact");
    app.click(Role::Button, "Commands…");
    assert!(app.has("Workspace >"));
    app.capture("desktop-commands-open");
    app.press(Key::Escape);
    assert!(!app.has("Workspace >"));
    app.press(Key::Enter);
    assert!(app.has("Workspace >"));
    app.press(Key::Escape);

    let hint = app.bounds("Right-click in this area");
    app.send(Input::PointerMoved {
        position: PointPx {
            x: ((hint.x0 + hint.x1) / 2.) as i32,
            y: ((hint.y0 + hint.y1) / 2.) as i32,
        },
    });
    for phase in [Phase::Pressed, Phase::Released] {
        app.send(Input::PointerButton {
            button: PointerButton::Secondary,
            phase,
        });
    }
    app.click(Role::MenuItemCheckBox, "Snap");
    assert!(!app.has("Workspace >") && app.has("Snap ON"));
}

#[test]
fn panes_fill_the_window_and_expensive_views_grow_without_losing_editor_state() {
    let mut app = Gallery::new();
    app.frame
        .resize(
            ExtentPx {
                width: 826,
                height: 475,
            },
            1.,
        )
        .unwrap();
    app.open_workspace("Data", "Tables & Trees");
    let original = app.bounds("Table");
    app.frame
        .resize(
            ExtentPx {
                width: 1120,
                height: 680,
            },
            1.,
        )
        .unwrap();
    app.capture("data-wide");
    let table = app.bounds("Table");
    assert!(table.width() > original.width() + 100.);
    assert!(table.height() > original.height() + 150.);
    assert!(app.bounds("Group").x1 >= table.x1 - 8.);
    assert!(app.bounds("Outline").height() > 370.);
    assert!(app.bounds("Select a row to inspect").y0 > app.bounds("Outline").y1);
    let panes: Vec<_> = app
        .nodes()
        .into_iter()
        .filter(|node| node.role() == Role::ScrollView)
        .collect();
    assert_eq!(panes.len(), 2);
    let first = panes[0].bounds().unwrap();
    let second = panes[1].bounds().unwrap();
    assert_eq!(first.x0, 8.);
    assert_eq!(second.x0 - first.x1, 8.);
    assert_eq!(second.x1, 1112.);
    assert_eq!((first.y1, second.y1), (672., 672.));
    assert!(
        panes
            .iter()
            .all(|node| node.scroll_x_max().unwrap_or(0.) == 0.)
    );

    app.click(Role::Tab, "Canvas");
    app.capture("drawing-wide");
    let canvas = app.bounds("Pixel canvas");
    assert!(canvas.width() > 324. && canvas.height() > 450.);
    app.open_workspace("Inputs", "Text & Forms");
    app.click(Role::TextInput, "Text field");
    assert!(app.frame.type_character('界'));
    let saved = app.frame.editor().unwrap().text().to_owned();
    app.send(Input::PointerLeft);
    let notes = |app: &mut Gallery| {
        app.nodes()
            .into_iter()
            .find(|node| node.role() == Role::MultilineTextInput)
            .unwrap()
            .bounds()
            .unwrap()
    };
    assert!(notes(&mut app).height() > 250.);
    app.frame
        .resize(
            ExtentPx {
                width: 426,
                height: 350,
            },
            1.,
        )
        .unwrap();
    app.capture("text-narrow");
    assert_eq!(app.frame.editor().unwrap().text(), saved);
    let narrow_notes = notes(&mut app);
    assert!(narrow_notes.height() < 190. && narrow_notes.y1 <= 342.);
    assert!(app.bounds("Text & Forms").y0 > app.bounds("Inputs").y0);
    assert!(
        app.nodes()
            .iter()
            .filter(|node| node.role() == Role::ScrollView)
            .all(|node| node.scroll_x_max().unwrap_or(0.) == 0.)
    );
    let note = app.bounds("Password (no copy)");
    let password = app.bounds("Password");
    assert!(note.y1 <= password.y0 && password.height() >= 30. && password.y1 <= 342.);
    app.click(Role::PasswordInput, "Password");
    assert!(app.frame.type_character('密'));

    app.click(Role::Tab, "Data");
    app.capture("data-narrow");
    let outline = app.bounds("Outline");
    let inspector = app.bounds("Select a row to inspect");
    assert!(outline.width() >= 190. && inspector.y0 > outline.y1 && inspector.height() >= 28.);
    assert!(app.bounds("Group").width() >= 58.);
}

#[test]
fn calendar_keeps_date_choice_when_browsing_and_step_caps_accept_the_added_area() {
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
    app.click(Role::Tab, "Inputs");
    let selected_dates = |app: &mut Gallery| {
        app.nodes()
            .into_iter()
            .filter(|n| {
                n.role() == Role::RadioButton && n.toggled() == Some(accesskit::Toggled::True)
            })
            .filter_map(|node| node.label().and_then(|label| label.parse::<u32>().ok()))
            .collect::<Vec<_>>()
    };
    app.click(Role::ComboBox, "Date");
    assert_eq!(selected_dates(&mut app), [15]);
    app.click(Role::RadioButton, "18");
    assert_eq!(app.combo_value("Date"), "2026-12-18");
    app.click(Role::ComboBox, "Date");
    assert_eq!(selected_dates(&mut app), [18]);
    assert!(app.bounds("18").width() >= 24.);
    app.capture("controls-narrow-selected-date");
    app.click(Role::Button, "Next");
    assert!(selected_dates(&mut app).is_empty());
    app.click(Role::Button, "Prev");
    assert_eq!(selected_dates(&mut app), [18]);
    app.press(Key::Escape);

    let completion = |app: &mut Gallery| {
        app.nodes()
            .into_iter()
            .find(|n| n.role() == Role::ProgressIndicator && n.label() == Some("Completion"))
            .and_then(|n| n.numeric_value())
    };
    assert_eq!(completion(&mut app), Some(35.));
    let amount = app.bounds("Amount");
    app.send(Input::PointerMoved {
        position: PointPx {
            x: amount.x0 as i32 + 22,
            y: (amount.y0 + 12.) as i32,
        },
    });
    for phase in [Phase::Pressed, Phase::Released] {
        app.send(Input::PointerButton {
            button: PointerButton::Primary,
            phase,
        });
    }
    let value = app
        .nodes()
        .into_iter()
        .find(|n| n.role() == Role::SpinButton && n.label() == Some("Amount"))
        .and_then(|n| n.numeric_value());
    assert_eq!(value, Some(30.));
    assert_eq!(completion(&mut app), Some(30.));
    assert!(app.has("Large disabled"));
    assert!(!app.has("Loading"));
    app.click(Role::Switch, "Show loading");
    assert!(app.has("Loading"));
    assert!(!app.has("Large disabled"));
    app.click(Role::Switch, "Show loading");
    assert!(!app.has("Loading"));
    assert!(app.has("Large disabled"));
}

#[test]
fn export_format_keeps_the_committed_choice_on_a_disabled_click_and_escape() {
    let mut app = Gallery::new();
    app.frame
        .resize(
            ExtentPx {
                width: 840,
                height: 640,
            },
            1.,
        )
        .unwrap();
    app.click(Role::Tab, "Inputs");
    let format = |app: &mut Gallery| {
        app.nodes()
            .into_iter()
            .find(|n| n.role() == Role::ComboBox && n.label() == Some("Export format"))
            .expect("visible export dropdown")
    };
    // While the menu is modal, its options replace the trigger in the
    // projected tree. Read the committed radio state from that scope.
    let checked = |app: &mut Gallery, label| {
        app.nodes().into_iter().any(|n| {
            n.role() == Role::MenuItemRadio
                && n.label() == Some(label)
                && n.toggled() == Some(accesskit::Toggled::True)
        })
    };
    assert_eq!(format(&mut app).value(), Some("PNG"));
    app.click(Role::ComboBox, "Export format");
    assert!(checked(&mut app, "PNG"));
    app.click(Role::MenuItemRadio, "WebP");
    assert_eq!(format(&mut app).value(), Some("WebP"));
    assert_eq!(format(&mut app).is_expanded(), Some(false));

    app.click(Role::ComboBox, "Export format");
    let options = app.nodes();
    assert!(
        options.iter().any(|n| n.role() == Role::MenuItemRadio
            && n.label() == Some("BMP")
            && n.is_disabled())
    );
    app.click(Role::MenuItemRadio, "BMP");
    assert!(checked(&mut app, "WebP"));
    app.press(Key::Escape);
    assert_eq!(format(&mut app).is_expanded(), Some(false));
    assert_eq!(format(&mut app).value(), Some("WebP"));
}

#[test]
fn narrow_workspaces_keep_nested_tabs_and_two_axis_scroll_reachable() {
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
    app.open_workspace("Data", "Tiles & Scroll");
    assert!(!app.has("Open details"));
    app.click(Role::GridCell, "Tile 0000");
    assert!(app.has("Selected tile 0000"));
    assert!(app.has("2D scroll · Drag bars"));
    assert!(app.nodes().iter().any(|n| n.role() == Role::ScrollView
        && n.scroll_x_max().unwrap_or(0.) > 0.
        && n.scroll_y_max().unwrap_or(0.) > 0.));
    app.open_workspace("Interface", "Tabs & Pages");
    assert!(!app.has("Tile 0000"));
    app.click(Role::Tab, "Settings");
    app.capture("navigation-narrow-settings");
    assert!(app.has("Advanced settings"));
    app.click(Role::Tab, "Canvas");
    app.click(Role::Tab, "Data");
    assert!(app.has("Selected tile 0000") && !app.has("Open details"));
    app.click(Role::Tab, "Interface");
    assert!(app.has("Advanced settings") && !app.has("Tile 0000"));
}

#[test]
fn drawing_prioritizes_the_canvas_without_clipping_palette_actions() {
    for (scale, suffix) in [(1_f64, "1x"), (1.25, "125x"), (2., "2x")] {
        let mut app = Gallery::new();
        app.frame
            .resize(
                ExtentPx {
                    width: (426. * scale).round() as u32,
                    height: (350. * scale).round() as u32,
                },
                scale,
            )
            .unwrap();
        app.click(Role::Tab, "Canvas");
        let canvas = app.bounds("Pixel canvas");
        let trigger = app.bounds("Color");
        assert!(canvas.width() >= 115. * scale && trigger.x0 > canvas.x1);
        assert!(!app.has("Apply") && !app.has("Hue"));
        let panes: Vec<_> = app
            .nodes()
            .into_iter()
            .filter(|n| n.role() == Role::ScrollView)
            .collect();
        assert_eq!(panes.len(), 2);
        assert!(panes.iter().all(|n| n.scroll_x_max().unwrap_or(0.) == 0.));
        app.send(Input::PointerLeft);
        app.capture(&format!("drawing-narrow-{suffix}"));
        app.click(Role::ComboBox, "Color");
        let apply = app.bounds("Apply");
        let cancel = app.bounds("Cancel");
        assert!(apply.width() >= 70. * scale && cancel.width() >= 70. * scale);
        assert!(app.has("Saturation and value plane"));
        for _ in 0..4 {
            app.press(Key::Tab(FocusDirection::Forward));
        }
        assert!(app.has("Hex") && app.frame.editor().is_some());
        assert_eq!(app.bounds("Apply"), apply);
        assert_eq!(app.bounds("Cancel"), cancel);
        app.press(Key::Escape);
        assert!(!app.has("Apply"));
        app.click(Role::Button, "MENU  >");
        assert!(app.has("OPEN DIALOG"));
        app.press(Key::Escape);
        assert!(!app.has("OPEN DIALOG"));
    }
}

#[test]
fn overlays_and_toolbar_overflow_stay_in_the_active_workspace() {
    let mut app = Gallery::new();
    app.open_workspace("Interface", "Menus");
    assert!(!app.has("More >"));
    app.frame
        .resize(
            ExtentPx {
                width: 270,
                height: 478,
            },
            1.,
        )
        .unwrap();
    app.click(Role::Button, "More >");
    app.capture("overflow");
    assert!(app.has("Settings"));
    app.press(Key::Escape);
    app.click(Role::Button, "Inspect");
    app.capture("overlay");
    assert!(app.has("SNAP: Cmd/Ctrl+G"));
    app.press(Key::Escape);
    assert!(!app.has("SNAP: Cmd/Ctrl+G"));
    app.frame
        .resize(
            ExtentPx {
                width: 764,
                height: 513,
            },
            1.25,
        )
        .unwrap();
    app.click(Role::Tab, "Canvas");
    app.click(Role::Button, "MENU  >");
    app.capture("canvas-menu");
    assert!(app.has("OPEN DIALOG"));
    app.press(Key::Escape);
    app.open_workspace("Data", "Tiles & Scroll");
    app.capture("narrow");
    assert!(app.has("Tile Grid & 2D Scroll"));
}
