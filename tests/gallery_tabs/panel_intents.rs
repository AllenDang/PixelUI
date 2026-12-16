//! App-owned results from the real Gallery callbacks, driven without an OS window.
use super::Gallery;
use accesskit::{Role, Toggled};
use pixelui::{
    desktop::DesktopEvent,
    input::{Input, Phase, PointerButton},
    raster::ExtentPx,
    scene::PointPx,
    widgets::{DialogOutcome, Texel, WidgetMessage},
};
use std::{cell::RefCell, rc::Rc};

#[test]
fn drawing_pick_pan_and_palette_commit_cancel_reach_the_real_panel() {
    let picks = Rc::new(RefCell::new(Vec::new()));
    let seen = picks.clone();
    let mut app = Gallery::observing(move |event| {
        if let DesktopEvent::Widget(WidgetMessage::CanvasPicked { texel, .. }) = event {
            seen.borrow_mut().push(*texel);
        }
    });
    app.frame
        .resize(
            ExtentPx {
                width: 533,
                height: 438,
            },
            1.25,
        )
        .unwrap();
    app.click(Role::Tab, "Drawing");
    let canvas = app.bounds("Pixel canvas");
    let center = PointPx {
        x: ((canvas.x0 + canvas.x1) / 2.) as i32,
        y: ((canvas.y0 + canvas.y1) / 2.) as i32,
    };
    // The unpanned 23 × 19 image is centered with 9 physical px per texel.
    app.click_at(center);
    assert!(app.has("Texel 11,9"));
    assert_eq!(*picks.borrow(), [Texel { x: 11, y: 9 }]);
    app.send(Input::PointerButton {
        button: PointerButton::Primary,
        phase: Phase::Pressed,
    });
    app.send(Input::PointerMoved {
        position: PointPx {
            x: center.x + 27,
            ..center
        },
    });
    app.send(Input::PointerButton {
        button: PointerButton::Primary,
        phase: Phase::Released,
    });
    assert!(app.has("Texel 11,9"));
    assert_eq!(picks.borrow().len(), 1, "pan must not emit a second pick");
    app.click_at(center);
    assert!(app.has("Texel 8,9"));
    assert_eq!(
        *picks.borrow(),
        [Texel { x: 11, y: 9 }, Texel { x: 8, y: 9 }]
    );

    let color = |app: &mut Gallery, label| {
        app.nodes()
            .into_iter()
            .find(|n| n.role() == Role::ColorWell && n.label() == Some(label))
            .unwrap()
            .value()
            .unwrap()
            .to_owned()
    };
    let ember = "#C55D3DFF";
    let mist = "#96C9FF80";
    assert_eq!(color(&mut app, "Saved"), ember);
    assert_eq!(color(&mut app, "Draft"), "#FFCD81FF"); // Lantern source, not the checkerboard.
    app.click(Role::Button, "Cancel");
    assert_eq!(color(&mut app, "Draft"), ember);
    app.click(Role::Button, "Mist");
    assert_eq!(color(&mut app, "Draft"), mist);
    assert_eq!(color(&mut app, "Saved"), ember);
    app.click(Role::Button, "Apply");
    assert_eq!(color(&mut app, "Saved"), mist);
    app.click(Role::Button, "Ember");
    assert_eq!(color(&mut app, "Draft"), ember);
    assert_eq!(color(&mut app, "Saved"), mist);
    app.click(Role::Button, "Cancel");
    assert_eq!(color(&mut app, "Draft"), mist);
    assert_eq!(color(&mut app, "Saved"), mist);
    let palette = app.bounds("Mist");
    app.send(Input::PointerMoved {
        position: PointPx {
            x: ((palette.x0 + palette.x1) / 2.) as i32,
            y: ((palette.y0 + palette.y1) / 2.) as i32,
        },
    });
    app.send(Input::Scroll {
        delta_x_px: 0,
        delta_y_px: 600,
    });
    assert!(
        app.nodes()
            .iter()
            .any(|node| node.scroll_y().is_some_and(|y| y > 0.)),
        "wheel must scroll the color pane"
    );
    app.capture("drawing-rgba-after-scroll");
    for (channel, expected) in [
        ("Red", 150.),
        ("Green", 201.),
        ("Blue", 255.),
        ("Opacity", 128.),
    ] {
        let value = app
            .nodes()
            .into_iter()
            .find(|n| n.role() == Role::Slider && n.label() == Some(channel))
            .and_then(|n| n.numeric_value());
        assert_eq!(value, Some(expected), "{channel}");
    }
}

#[test]
fn studio_plane_and_keyboard_keep_alpha_and_synchronize_the_hex_draft() {
    use pixelui::input::Key;
    let mut app = Gallery::observing(|event| {
        assert!(
            !matches!(event, DesktopEvent::Widget(WidgetMessage::Custom { .. })),
            "private plane event leaked"
        );
    });
    app.frame
        .resize(
            ExtentPx {
                width: 920,
                height: 680,
            },
            1.,
        )
        .unwrap();
    app.click(Role::Tab, "Drawing");
    app.click(Role::Button, "Mist");
    let plane = app.bounds("Saturation and value plane");
    app.click_at(PointPx {
        x: plane.x0 as i32,
        y: plane.y0 as i32,
    });
    let value = |app: &mut Gallery, role, label: &str| {
        app.nodes()
            .into_iter()
            .find(|node| node.role() == role && node.label() == Some(label))
            .and_then(|node| node.value().map(str::to_owned))
            .unwrap()
    };
    assert_eq!(value(&mut app, Role::TextInput, "Hex"), "#FFFFFF80");
    assert_eq!(value(&mut app, Role::ColorWell, "Draft"), "#FFFFFF80");
    assert_eq!(value(&mut app, Role::ColorWell, "Saved"), "#C55D3DFF");
    app.press(Key::Right);
    let next = value(&mut app, Role::ColorWell, "Draft");
    assert_ne!(next, "#FFFFFF80");
    assert!(next.ends_with("80"));
    assert_eq!(value(&mut app, Role::TextInput, "Hex"), next);
    app.click(Role::Button, "Apply");
    assert_eq!(value(&mut app, Role::ColorWell, "Saved"), next);
}

#[test]
fn color_hex_previews_only_complete_values_and_commits_through_apply_or_enter() {
    use accesskit::{Action, ActionData, ActionRequest, TreeId};
    use pixelui::{
        input::Key,
        scene::Rgba,
        widgets::{ColorChange, PickerChange},
    };

    let changes = Rc::new(RefCell::new(Vec::new()));
    let seen = changes.clone();
    let mut app = Gallery::observing(move |event| match event {
        DesktopEvent::Widget(WidgetMessage::PickerChanged {
            change: PickerChange::Color(change),
            ..
        }) => {
            seen.borrow_mut().push(*change);
        }
        DesktopEvent::Widget(WidgetMessage::TextChanged { .. }) => panic!("picker text is private"),
        _ => {}
    });
    app.frame
        .resize(
            ExtentPx {
                width: 533,
                height: 438,
            },
            1.25,
        )
        .unwrap();
    app.click(Role::Tab, "Drawing");
    app.click(Role::TextInput, "Hex");
    let field = app
        .frame
        .accessibility_tree()
        .unwrap()
        .nodes
        .into_iter()
        .find(|(_, node)| node.role() == Role::TextInput && node.label() == Some("Hex"))
        .unwrap()
        .0;
    let set_hex = |app: &mut Gallery, text: &str| {
        app.frame.accessibility_action(ActionRequest {
            action: Action::SetValue,
            target_tree: TreeId::ROOT,
            target_node: field,
            data: Some(ActionData::Value(text.into())),
        });
        app.dispatch_pending(None);
    };
    let swatch = |app: &mut Gallery, label: &str| {
        app.nodes()
            .into_iter()
            .find(|node| node.role() == Role::ColorWell && node.label() == Some(label))
            .and_then(|node| node.value().map(str::to_owned))
            .unwrap()
    };
    let applied = Rgba {
        red: 0x12,
        green: 0xAB,
        blue: 0,
        alpha: 0x80,
    };
    let ember = "#C55D3DFF";

    set_hex(&mut app, "#12ab008");
    assert_eq!(app.frame.editor().unwrap().text(), "#12ab008");
    assert!(app.has("Invalid hex: 6 or 8 digits"));
    assert_eq!(swatch(&mut app, "Draft"), ember);
    assert!(
        app.nodes()
            .iter()
            .any(|node| node.label() == Some("Apply") && node.is_disabled())
    );
    app.press(Key::Enter);
    assert!(changes.borrow().is_empty());
    app.press(Key::Escape);
    assert_eq!(app.frame.editor().unwrap().text(), ember);
    changes.borrow_mut().clear();

    set_hex(&mut app, "#12ab008");
    app.frame.preedit("0", Some((1, 1)));
    app.press(Key::Enter);
    assert_eq!(swatch(&mut app, "Draft"), ember);
    assert!(changes.borrow().is_empty());
    assert!(app.frame.commit("0"));
    app.dispatch_pending(None);
    assert_eq!(app.frame.editor().unwrap().text(), "#12ab0080");
    assert_eq!(swatch(&mut app, "Draft"), "#12AB0080");
    assert_eq!(swatch(&mut app, "Saved"), ember);
    app.press(Key::Enter);
    assert_eq!(swatch(&mut app, "Saved"), "#12AB0080");
    assert_eq!(
        *changes.borrow(),
        [
            ColorChange::Preview(applied),
            ColorChange::Committed(applied)
        ]
    );

    set_hex(&mut app, "#ABCDEF");
    assert_eq!(swatch(&mut app, "Draft"), "#ABCDEFFF");
    assert_eq!(swatch(&mut app, "Saved"), "#12AB0080");
    app.click(Role::Button, "Cancel");
    assert_eq!(swatch(&mut app, "Draft"), "#12AB0080");
    assert_eq!(
        changes.borrow().last(),
        Some(&ColorChange::Cancelled(applied))
    );

    set_hex(&mut app, "#ABCDEF");
    app.click(Role::Button, "Apply");
    assert_eq!(swatch(&mut app, "Saved"), "#ABCDEFFF");
}

#[test]
fn desktop_submenu_cancel_preserves_snap_then_accept_resets_it() {
    let resolutions = Rc::new(RefCell::new(Vec::new()));
    let seen = resolutions.clone();
    let mut app = Gallery::observing(move |event| {
        if let DesktopEvent::Widget(WidgetMessage::DialogResolved { outcome, .. }) = event {
            seen.borrow_mut().push(*outcome);
        }
    });
    app.frame
        .resize(
            ExtentPx {
                width: 426,
                height: 350,
            },
            1.,
        )
        .unwrap();
    app.click(Role::Tab, "Desktop");
    app.click(Role::Button, "Commands…");
    app.click(Role::MenuItemCheckBox, "Snap");
    assert!(app.has("Snap ON"));

    let snap = |app: &mut Gallery| {
        app.nodes()
            .into_iter()
            .find(|n| n.role() == Role::MenuItemCheckBox && n.label() == Some("Snap"))
            .and_then(|n| n.toggled())
            .unwrap()
    };
    let reset = |app: &mut Gallery| {
        app.click(Role::Button, "Commands…");
        assert_eq!(snap(app), Toggled::True);
        app.click(Role::MenuItem, "Workspace >");
        app.click(Role::MenuItem, "Reset");
        assert!(app.has("Reset workspace state?"));
    };
    reset(&mut app);
    app.click(Role::Button, "Cancel");
    assert!(app.has("Cancelled"));
    let tree = app.frame.accessibility_tree().unwrap();
    let focused = tree
        .nodes
        .into_iter()
        .find(|(id, _)| *id == tree.focus)
        .unwrap()
        .1;
    assert_eq!(focused.label(), Some("Commands…"));
    assert!(!focused.is_disabled());
    reset(&mut app);
    app.click(Role::Button, "Reset");
    assert!(app.has("Reset accepted · Snap OFF"));
    assert_eq!(
        *resolutions.borrow(),
        [DialogOutcome::Cancelled, DialogOutcome::Accepted]
    );
    app.click(Role::Button, "Commands…");
    assert_eq!(snap(&mut app), Toggled::False);
}

#[test]
fn calendar_time_controls_update_the_selected_date_readout_without_changing_the_day() {
    let mut app = Gallery::new();
    app.frame
        .resize(
            ExtentPx {
                width: 840,
                height: 620,
            },
            1.,
        )
        .unwrap();
    app.click(Role::RadioButton, "18");
    assert!(app.has("2026-12-18 09:00"));
    for (label, readout) in [("Hr", "2026-12-18 10:00"), ("Min", "2026-12-18 10:01")] {
        let bounds = app.bounds(label);
        app.click_at(PointPx {
            x: bounds.x1 as i32 - 4,
            y: ((bounds.y0 + bounds.y1) / 2.) as i32,
        });
        assert!(
            app.has(readout),
            "{label} should update the app-owned readout"
        );
    }
    app.click(Role::Button, "Next");
    assert!(app.has("2027-01"));
    assert!(app.has("2026-12-18 10:01"));
}

#[test]
fn settings_sheet_distinguishes_apply_from_escape() {
    use pixelui::input::Key;
    let outcomes = Rc::new(RefCell::new(Vec::new()));
    let seen = outcomes.clone();
    let mut app = Gallery::observing(move |event| {
        if let DesktopEvent::Widget(WidgetMessage::DialogResolved { node, outcome }) = event {
            seen.borrow_mut().push((*node, *outcome));
        }
    });
    app.frame
        .resize(
            ExtentPx {
                width: 840,
                height: 620,
            },
            1.,
        )
        .unwrap();
    app.click(Role::Tab, "Desktop");
    app.click(Role::Button, "Settings");
    assert!(app.has("Workspace preferences"));
    app.click(Role::Button, "Apply");
    assert!(!app.has("Workspace preferences"));
    assert!(app.has("Preferences applied"));
    app.click(Role::Button, "Settings");
    app.press(Key::Escape);
    assert!(!app.has("Workspace preferences"));
    assert!(app.has("Dismissed"));
    let seen = outcomes.borrow();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[0], (seen[1].0, DialogOutcome::Accepted));
    assert_eq!(seen[1].1, DialogOutcome::Dismissed);
}

#[test]
fn outline_selection_and_keyboard_expansion_update_the_real_inspector() {
    use pixelui::input::Key;
    let mut app = Gallery::new();
    app.frame
        .resize(
            ExtentPx {
                width: 840,
                height: 620,
            },
            1.,
        )
        .unwrap();
    app.click(Role::Tab, "Data");
    let row = |app: &mut Gallery, label| {
        app.frame
            .accessibility_tree()
            .unwrap()
            .nodes
            .into_iter()
            .find(|(_, n)| n.role() == Role::TreeItem && n.label() == Some(label))
    };
    let folder = row(&mut app, "Folder 1").unwrap().0;
    let child = row(&mut app, "File 01").unwrap().0;
    app.click(Role::TreeItem, "Folder 1");
    assert!(app.has("Selected key 1100"));
    app.press(Key::Left);
    assert!(app.has("Collapsed 1100"));
    assert!(row(&mut app, "File 01").is_none());
    let (id, collapsed) = row(&mut app, "Folder 1").unwrap();
    assert_eq!(id, folder);
    assert_eq!(collapsed.is_expanded(), Some(false));
    assert_eq!(collapsed.is_selected(), Some(true));
    app.press(Key::Right);
    assert!(app.has("Expanded 1100"));
    assert_eq!(row(&mut app, "File 01").unwrap().0, child);
    app.click(Role::TreeItem, "File 01");
    assert!(app.has("Selected key 1101"));
    assert_eq!(
        row(&mut app, "File 01").unwrap().1.is_selected(),
        Some(true)
    );
}

#[test]
fn searchable_selects_commit_keyboard_and_ax_choices_without_losing_hidden_tags() {
    use accesskit::{Action, ActionData, ActionRequest, TreeId};
    use pixelui::input::Key;

    let changes = Rc::new(RefCell::new(Vec::new()));
    let observed = changes.clone();
    let mut app = Gallery::observing(move |event| match event {
        DesktopEvent::Widget(WidgetMessage::SelectChanged { node }) => {
            observed.borrow_mut().push(*node)
        }
        DesktopEvent::Widget(WidgetMessage::TextChanged { .. }) => {
            panic!("picker query is private")
        }
        _ => {}
    });
    app.frame
        .resize(
            ExtentPx {
                width: 900,
                height: 680,
            },
            1.,
        )
        .unwrap();
    app.click(Role::Tab, "Text");
    app.click(Role::ComboBox, "Brush preset");
    app.frame.preedit("mo", Some((2, 2)));
    assert!(app.has("Ink pen"));
    app.press(Key::Enter);
    assert!(changes.borrow().is_empty());
    assert!(app.frame.commit("墨"));
    assert!(app.has("墨笔"));
    assert!(!app.has("Ink pen"));
    app.press(Key::Down);
    app.press(Key::Enter);
    assert!(app.nodes().iter().any(|node| node.role() == Role::ComboBox
        && node.label() == Some("Brush preset")
        && node.value() == Some("墨笔")));

    app.click(Role::ComboBox, "Asset tags");
    app.click(Role::ListBoxOption, "Ink");
    app.click(Role::SearchInput, "Search");
    let query = app
        .frame
        .accessibility_tree()
        .unwrap()
        .nodes
        .into_iter()
        .find(|(_, node)| node.role() == Role::SearchInput && node.label() == Some("Search"))
        .unwrap()
        .0;
    app.frame.accessibility_action(ActionRequest {
        action: Action::SetValue,
        target_tree: TreeId::ROOT,
        target_node: query,
        data: Some(ActionData::Value("Sk".into())),
    });
    app.dispatch_pending(None);
    assert!(!app.has("Ink"));
    let sky = app
        .frame
        .accessibility_tree()
        .unwrap()
        .nodes
        .into_iter()
        .find(|(_, node)| node.role() == Role::ListBoxOption && node.label() == Some("Sky"))
        .unwrap()
        .0;
    app.frame.accessibility_action(ActionRequest {
        action: Action::Click,
        target_tree: TreeId::ROOT,
        target_node: sky,
        data: None,
    });
    app.dispatch_pending(None);
    app.press(Key::Tab(pixelui::scene::FocusDirection::Forward));
    app.press(Key::Enter);
    assert!(app.nodes().iter().any(|node| node.role() == Role::ComboBox
        && node.label() == Some("Asset tags")
        && node.value() == Some("2 selected")));
    assert_eq!(changes.borrow().len(), 2);

    app.click(Role::ComboBox, "Asset tags");
    app.click(Role::ListBoxOption, "Ink");
    app.press(Key::Escape);
    assert!(app.has("2 selected"));
    assert_eq!(changes.borrow().len(), 2);

    app.click(Role::ComboBox, "Asset tags");
    app.click(Role::ListBoxOption, "Ink");
    app.click_at(PointPx { x: 0, y: 0 });
    assert!(app.has("2 selected"));
    assert_eq!(changes.borrow().len(), 2);
}
