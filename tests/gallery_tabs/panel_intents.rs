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

fn color_entry(app: &mut Gallery, label: &str) -> String {
    app.nodes()
        .into_iter()
        .find(|node| node.role() == Role::TextInput && node.label() == Some(label))
        .and_then(|node| node.value().map(str::to_owned))
        .unwrap_or_else(|| panic!("missing {label} input"))
}

fn scroll_color_popup(app: &mut Gallery) {
    let plane = app.bounds("Saturation and value plane");
    app.send(Input::PointerMoved {
        position: PointPx {
            x: ((plane.x0 + plane.x1) / 2.) as i32,
            y: ((plane.y0 + plane.y1) / 2.) as i32,
        },
    });
    app.send(Input::Scroll {
        delta_x_px: 0,
        delta_y_px: 600,
    });
    app.frame.submit(None, |_, _, _| Ok(())).unwrap();
}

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
    app.click(Role::Tab, "Canvas");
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

    assert_eq!(app.combo_value("Color"), "#FFCD81FF");
    assert!(!app.has("Apply"));
    app.click(Role::ComboBox, "Color");
    app.capture("color-open-narrow");
    assert!(!app.has("Draft") && !app.has("Saved"));
    scroll_color_popup(&mut app);
    let ember = "#C55D3DFF";
    let mist = "#96C9FF80";
    assert_eq!(color_entry(&mut app, "Hex"), "#FFCD81FF"); // Lantern source, not the checkerboard.
    app.click(Role::Button, "Cancel");
    assert_eq!(app.combo_value("Color"), ember);
    app.click(Role::ComboBox, "Color");
    scroll_color_popup(&mut app);
    app.click(Role::Button, "Mist");
    assert_eq!(color_entry(&mut app, "Hex"), mist);
    app.click(Role::Button, "Apply");
    assert_eq!(app.combo_value("Color"), mist);
    app.click(Role::ComboBox, "Color");
    scroll_color_popup(&mut app);
    app.click(Role::Button, "Ember");
    assert_eq!(color_entry(&mut app, "Hex"), ember);
    app.click(Role::Button, "Cancel");
    assert_eq!(app.combo_value("Color"), mist);
    app.click(Role::ComboBox, "Color");
    scroll_color_popup(&mut app);
    assert_eq!(color_entry(&mut app, "Hex"), mist);
    assert!(
        app.nodes()
            .iter()
            .any(|node| node.scroll_y().is_some_and(|y| y > 0.)),
        "wheel must scroll the color pane"
    );
    app.click(Role::Button, "Color format: Hex");
    assert_eq!(color_entry(&mut app, "RGBA"), "150, 201, 255, 128");
    app.capture("color-exact-narrow");
    assert!(app.has("Apply") && app.has("Cancel"));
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
    app.click(Role::Tab, "Canvas");
    app.click(Role::ComboBox, "Color");
    app.capture("color-open-desktop");
    let sliders: Vec<_> = app
        .nodes()
        .into_iter()
        .filter(|node| node.role() == Role::Slider)
        .collect();
    assert_eq!(sliders.len(), 2);
    assert!(sliders.iter().any(|n| n.label() == Some("Hue")));
    assert!(sliders.iter().any(|n| n.label() == Some("Opacity")));
    app.click(Role::Button, "Mist");
    let plane = app.bounds("Saturation and value plane");
    app.click_at(PointPx {
        x: plane.x0 as i32,
        y: plane.y0 as i32,
    });
    assert_eq!(color_entry(&mut app, "Hex"), "#FFFFFF80");
    app.press(Key::Right);
    let next = color_entry(&mut app, "Hex");
    assert_ne!(next, "#FFFFFF80");
    assert!(next.ends_with("80"));
    app.click(Role::Button, "Apply");
    assert_eq!(app.combo_value("Color"), next);
    assert!(!app.has("Saturation and value plane"));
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
    app.click(Role::Tab, "Canvas");
    let open = |app: &mut Gallery| {
        app.click(Role::ComboBox, "Color");
        scroll_color_popup(app);
        app.click(Role::TextInput, "Hex");
    };
    open(&mut app);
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
    assert!(
        app.nodes()
            .iter()
            .any(|node| node.label() == Some("Apply") && node.is_disabled())
    );
    app.press(Key::Enter);
    assert!(changes.borrow().is_empty());
    app.press(Key::Escape);
    assert_eq!(app.combo_value("Color"), ember);
    assert!(app.frame.editor().is_none());
    open(&mut app);
    changes.borrow_mut().clear();

    set_hex(&mut app, "#12ab008");
    app.frame.preedit("0", Some((1, 1)));
    app.press(Key::Enter);
    assert!(changes.borrow().is_empty());
    assert!(app.frame.commit("0"));
    app.dispatch_pending(None);
    assert_eq!(app.frame.editor().unwrap().text(), "#12ab0080");
    app.press(Key::Enter);
    assert_eq!(app.combo_value("Color"), "#12AB0080");
    assert_eq!(
        *changes.borrow(),
        [
            ColorChange::Preview(applied),
            ColorChange::Committed(applied)
        ]
    );

    open(&mut app);
    set_hex(&mut app, "#ABCDEF");
    assert!(app.has("#ABCDEF"));
    app.click(Role::Button, "Cancel");
    assert_eq!(app.combo_value("Color"), "#12AB0080");
    assert_eq!(
        changes.borrow().last(),
        Some(&ColorChange::Cancelled(applied))
    );

    open(&mut app);
    set_hex(&mut app, "#ABCDEF");
    app.click(Role::Button, "Apply");
    assert_eq!(app.combo_value("Color"), "#ABCDEFFF");
}

#[test]
fn color_format_and_opacity_share_one_draft_without_committing_invalid_rgba() {
    use accesskit::{Action, ActionData, ActionRequest, TreeId};
    use pixelui::{
        input::Key,
        scene::Rgba,
        widgets::{ColorChange, PickerChange},
    };
    let commits = Rc::new(RefCell::new(Vec::new()));
    let observed = commits.clone();
    let mut app = Gallery::observing(move |event| {
        if let DesktopEvent::Widget(WidgetMessage::PickerChanged {
            change: PickerChange::Color(ColorChange::Committed(value)),
            ..
        }) = event
        {
            observed.borrow_mut().push(*value);
        }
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
    app.click(Role::Tab, "Canvas");
    app.click(Role::ComboBox, "Color");
    app.click(Role::Button, "Color format: Hex");
    assert_eq!(color_entry(&mut app, "RGBA"), "197, 93, 61, 255");

    let set = |app: &mut Gallery, name: &str, role, data| {
        let tree = app.frame.accessibility_tree().unwrap();
        let (id, _) = tree
            .nodes
            .iter()
            .find(|(_, node)| node.role() == role && node.label() == Some(name))
            .unwrap();
        app.frame.accessibility_action(ActionRequest {
            action: Action::SetValue,
            target_tree: TreeId::ROOT,
            target_node: *id,
            data: Some(data),
        });
        app.dispatch_pending(None);
    };
    let set_rgba = |app: &mut Gallery, value: &str| {
        set(
            app,
            "RGBA",
            Role::TextInput,
            ActionData::Value(value.into()),
        )
    };
    app.click(Role::TextInput, "RGBA");
    set_rgba(&mut app, "28, 64, 128, 32");
    set_rgba(&mut app, "28, 64, 128, 300");
    assert!(app.has("Enter 4 bytes (0–255)"));
    assert!(
        app.nodes()
            .iter()
            .any(|n| n.label() == Some("Apply") && n.is_disabled())
    );
    app.press(Key::Enter);
    assert!(commits.borrow().is_empty());
    app.click(Role::Button, "Color format: RGBA");
    assert_eq!(color_entry(&mut app, "Hex"), "#1C408020");
    set(
        &mut app,
        "Opacity",
        Role::Slider,
        ActionData::NumericValue(64.),
    );
    assert_eq!(color_entry(&mut app, "Hex"), "#1C408040");
    app.click(Role::Button, "Color format: Hex");
    assert_eq!(color_entry(&mut app, "RGBA"), "28, 64, 128, 64");
    app.capture("color-rgba-desktop");
    app.click(Role::Button, "Apply");
    assert_eq!(app.combo_value("Color"), "#1C408040");
    assert_eq!(
        *commits.borrow(),
        [Rgba {
            red: 28,
            green: 64,
            blue: 128,
            alpha: 64
        }]
    );
    app.click(Role::ComboBox, "Color");
    set_rgba(&mut app, "255, 255, 255, 0");
    app.click_at(PointPx { x: 0, y: 0 });
    assert_eq!(app.combo_value("Color"), "#1C408040");
    assert_eq!(commits.borrow().len(), 1);
}

#[test]
fn color_popup_tab_scrolls_to_exact_entry_without_a_mouse_wheel() {
    use pixelui::{input::Key, scene::FocusDirection};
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
    app.click(Role::Tab, "Canvas");
    app.click(Role::ComboBox, "Color");
    let focus = |app: &mut Gallery| {
        let tree = app.frame.accessibility_tree().unwrap();
        tree.nodes
            .iter()
            .find(|(id, _)| *id == tree.focus)
            .unwrap()
            .1
            .label()
            .unwrap()
            .to_owned()
    };
    assert_eq!(focus(&mut app), "Saturation and value plane");
    for name in ["Hue", "Opacity", "Color format: Hex", "Hex"] {
        app.press(Key::Tab(FocusDirection::Forward));
        assert_eq!(focus(&mut app), name);
    }
    assert!(app.frame.editor().is_some());
    app.press(Key::Tab(FocusDirection::Backward));
    assert_eq!(focus(&mut app), "Color format: Hex");
    app.press(Key::Enter);
    app.press(Key::Tab(FocusDirection::Forward));
    assert_eq!(focus(&mut app), "RGBA");
    app.press(Key::Escape);
    assert_eq!(focus(&mut app), "Color");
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
    app.open_workspace("Interface", "Menus");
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
    app.click(Role::Tab, "Inputs");
    assert_eq!(app.combo_value("Date"), "2026-12-15");
    assert_eq!(app.combo_value("Time"), "09:00");
    assert!(!app.has("Hr") && !app.has("Next"));
    app.click(Role::ComboBox, "Date");
    app.press(pixelui::input::Key::Right);
    assert!(app.has("Next")); // Navigation moves focus, not the saved date.
    app.click(Role::RadioButton, "18");
    assert_eq!(app.combo_value("Date"), "2026-12-18");
    assert!(app.has("2026-12-18 09:00"));
    let step = |app: &mut Gallery, label| {
        let bounds = app.bounds(label);
        app.click_at(PointPx {
            x: bounds.x1 as i32 - 4,
            y: ((bounds.y0 + bounds.y1) / 2.) as i32,
        });
    };
    app.click(Role::ComboBox, "Time");
    step(&mut app, "Hr");
    app.click_at(PointPx { x: 0, y: 0 });
    assert_eq!(app.combo_value("Time"), "09:00");
    app.click(Role::ComboBox, "Time");
    step(&mut app, "Hr");
    step(&mut app, "Min");
    app.click(Role::Button, "Apply");
    assert_eq!(app.combo_value("Time"), "10:01");
    assert!(app.has("2026-12-18 10:01"));
}

#[test]
fn date_time_popup_uses_one_draft_and_commits_the_pair_once() {
    use accesskit::{Action, ActionRequest, TreeId};
    use pixelui::{
        input::Key,
        widgets::{CivilDate, CivilMonth, CivilTime, PickerChange},
    };
    let events = Rc::new(RefCell::new(Vec::new()));
    let observed = events.clone();
    let mut app = Gallery::observing(move |event| match event {
        DesktopEvent::Widget(WidgetMessage::PickerChanged { change, .. }) => {
            observed.borrow_mut().push(*change)
        }
        DesktopEvent::Widget(
            WidgetMessage::ListSelected { .. } | WidgetMessage::ListActivated { .. },
        ) => panic!("private time column emitted an event"),
        _ => {}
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
    app.click(Role::Tab, "Inputs");
    assert_eq!(app.combo_value("Date & time"), "2026-12-15 09:00");
    assert!(!app.has("Hours"));
    let action = |app: &mut Gallery, node, action| {
        app.frame.accessibility_action(ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node: node,
            data: None,
        });
        app.dispatch_pending(None);
    };
    let edit = |app: &mut Gallery| {
        app.click(Role::ComboBox, "Date & time");
        app.click(Role::RadioButton, "18");
        let tree = app.frame.accessibility_tree().unwrap();
        let (hours, _) = tree
            .nodes
            .iter()
            .find(|(_, n)| n.role() == Role::ListBox && n.label() == Some("Hours"))
            .unwrap();
        action(app, *hours, Action::Focus);
        app.press(Key::Down);
        let tree = app.frame.accessibility_tree().unwrap();
        let (_, minutes) = tree
            .nodes
            .iter()
            .find(|(_, n)| n.role() == Role::ListBox && n.label() == Some("Minutes"))
            .unwrap();
        let (row, _) = tree
            .nodes
            .iter()
            .find(|(id, n)| minutes.children().contains(id) && n.label() == Some("01"))
            .unwrap();
        action(app, *row, Action::Click);
        assert!(app.has("Apply"));
    };
    edit(&mut app);
    app.capture("datetime-open-narrow");
    assert!(events.borrow().is_empty());
    app.press(Key::Escape);
    assert_eq!(app.combo_value("Date & time"), "2026-12-15 09:00");
    edit(&mut app);
    app.click(Role::Button, "Apply");
    assert_eq!(app.combo_value("Date & time"), "2026-12-18 10:01");
    assert_eq!(app.combo_value("Time"), "09:00");
    let date = CivilDate::new(CivilMonth::new(2026, 12).unwrap(), 18).unwrap();
    let time = CivilTime::new(10, 1).unwrap();
    assert_eq!(*events.borrow(), [PickerChange::DateTime { date, time }]);
    app.click(Role::ComboBox, "Date & time");
    app.click(Role::Button, "Next");
    assert!(app.has("2027-01"));
    app.click(Role::Button, "Apply");
    assert_eq!(events.borrow().len(), 1);
    assert_eq!(app.combo_value("Date & time"), "2026-12-18 10:01");
    app.frame
        .resize(
            ExtentPx {
                width: 920,
                height: 680,
            },
            1.,
        )
        .unwrap();
    app.capture("datetime-closed-desktop");
    app.click(Role::ComboBox, "Date & time");
    assert!(app.has("2026-12"));
    app.capture("datetime-open-desktop");
    app.click_at(PointPx { x: 0, y: 0 });
    assert_eq!(app.combo_value("Date & time"), "2026-12-18 10:01");
    assert!(!app.has("Hours"));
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
    app.open_workspace("Interface", "Menus");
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
    app.open_workspace("Data", "Tables & Trees");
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
    app.open_workspace("Inputs", "Text & Forms");
    app.click(Role::ComboBox, "Brush preset");
    assert!(app.has("Drawing tools"));
    assert!(
        app.nodes()
            .iter()
            .any(|node| node.label() == Some("Watercolor (not installed)")
                && node.is_disabled()
                && !node.supports_action(Action::Click))
    );
    app.click(Role::ListBoxOption, "Watercolor (not installed)");
    assert!(changes.borrow().is_empty());
    app.click(Role::SearchInput, "Search");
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
    assert!(!app.has("Materials") && app.has("Subject"));
    assert!(app.has("Remove Ink"));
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
    app.click(Role::Button, "Apply");
    assert!(app.nodes().iter().any(|node| node.role() == Role::ComboBox
        && node.label() == Some("Asset tags")
        && node.value() == Some("2 selected")));
    assert_eq!(changes.borrow().len(), 2);

    app.click(Role::ComboBox, "Asset tags");
    app.click(Role::Button, "Remove Ink");
    assert!(!app.has("Remove Ink") && app.has("Remove Sky"));
    app.press(Key::Escape);
    assert!(app.has("2 selected"));
    assert_eq!(changes.borrow().len(), 2);

    app.click(Role::ComboBox, "Asset tags");
    app.click(Role::Button, "Clear");
    assert!(!app.has("Remove Ink") && !app.has("Remove Sky"));
    app.click_at(PointPx { x: 0, y: 0 });
    assert!(app.has("2 selected"));
    assert_eq!(changes.borrow().len(), 2);
    app.click(Role::ComboBox, "Asset tags");
    assert!(app.has("Remove Ink") && app.has("Remove Sky"));
    app.capture("select-chips");
    app.click(Role::Button, "Remove Ink");
    app.click(Role::Button, "Apply");
    assert_eq!(app.combo_value("Asset tags"), "1 selected");
    assert_eq!(changes.borrow().len(), 3);
}

#[test]
fn editable_combo_uses_catalog_results_for_strict_mode_and_saves_free_text_explicitly() {
    use accesskit::{Action, ActionData, ActionRequest, TreeId};
    use pixelui::input::Key;
    let changes = Rc::new(RefCell::new(Vec::new()));
    let seen = changes.clone();
    let mut app = Gallery::observing(move |event| match event {
        DesktopEvent::Widget(WidgetMessage::ComboChanged { node }) => seen.borrow_mut().push(*node),
        DesktopEvent::Widget(
            WidgetMessage::TextChanged { .. } | WidgetMessage::ListActivated { .. },
        ) => panic!("private ComboBox event leaked"),
        _ => {}
    });
    app.frame
        .resize(
            ExtentPx {
                width: 1033,
                height: 594,
            },
            1.25,
        )
        .unwrap();
    app.open_workspace("Inputs", "Text & Forms");
    let field = |app: &mut Gallery, label: &str| {
        let tree = app.frame.accessibility_tree().unwrap();
        tree.nodes
            .into_iter()
            .find(|(_, node)| node.label() == Some(label) && node.role() == Role::EditableComboBox)
            .unwrap_or_else(|| panic!("missing editable combo {label}"))
    };
    let set = |app: &mut Gallery, label: &str, text: &str| {
        let (id, _) = field(app, label);
        app.frame.accessibility_action(ActionRequest {
            action: Action::SetValue,
            target_tree: TreeId::ROOT,
            target_node: id,
            data: Some(ActionData::Value(text.into())),
        });
        app.dispatch_pending(None);
    };
    app.click(Role::EditableComboBox, "Render engine");
    set(&mut app, "Render engine", "not an engine");
    assert!(app.has("No matches"));
    app.press(Key::Enter);
    assert!(changes.borrow().is_empty());
    set(&mut app, "Render engine", "ra");
    assert!(app.has("Raster"));
    app.press(Key::Down);
    let (engine, widget) = field(&mut app, "Render engine");
    assert!(widget.active_descendant().is_some());
    app.capture("combo-async-results");
    app.frame.preedit("拼", Some((0, 0)));
    app.press(Key::Enter);
    assert!(changes.borrow().is_empty());
    app.press(Key::Escape);
    assert_eq!(field(&mut app, "Render engine").1.is_expanded(), Some(true));
    app.frame.preedit("", None); // The platform, not the combo, ends the mark.
    app.press(Key::Enter);
    assert_eq!(field(&mut app, "Render engine").1.value(), Some("Raster"));
    assert_eq!(
        field(&mut app, "Render engine").1.is_expanded(),
        Some(false)
    );
    assert_eq!(changes.borrow().len(), 1);
    assert!(app.frame.accessibility_tree().unwrap().focus == engine);

    set(&mut app, "Custom tag", "Temp");
    app.click_at(PointPx { x: 0, y: 0 });
    assert_eq!(field(&mut app, "Custom tag").1.value(), Some("Draft"));
    set(&mut app, "Custom tag", "Ink layer");
    app.press(Key::Enter);
    assert_eq!(field(&mut app, "Custom tag").1.value(), Some("Ink layer"));
    assert_eq!(changes.borrow().len(), 2);
}

#[test]
fn desktop_reports_options_unavailable_in_the_basic_native_host() {
    let mut app = Gallery::new();
    app.click(Role::Tab, "Desktop");
    for button in ["Open images…", "Export folder…"] {
        app.click(Role::Button, button);
        assert!(app.has("Batch/folder chooser unavailable in this shell"));
    }
}

#[test]
fn font_picker_filters_catalog_and_only_apply_changes_the_saved_font() {
    use accesskit::{Action, ActionData, ActionRequest, TreeId};
    use pixelui::input::Key;
    let changes = Rc::new(RefCell::new(0));
    let seen = changes.clone();
    let mut app = Gallery::observing(move |event| match event {
        DesktopEvent::Widget(WidgetMessage::FontChanged { .. }) => *seen.borrow_mut() += 1,
        DesktopEvent::Widget(
            WidgetMessage::ListSelected { .. }
            | WidgetMessage::ListActivated { .. }
            | WidgetMessage::TextChanged { .. },
        ) => panic!("private font event escaped"),
        _ => {}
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
    app.open_workspace("Inputs", "Text & Forms");
    let saved = app.combo_value("Font");
    let set = |app: &mut Gallery, name, role, data| {
        let tree = app.frame.accessibility_tree().unwrap();
        let (id, _) = tree
            .nodes
            .iter()
            .find(|(_, n)| n.role() == role && n.label() == Some(name))
            .unwrap();
        app.frame.accessibility_action(ActionRequest {
            action: Action::SetValue,
            target_tree: TreeId::ROOT,
            target_node: *id,
            data: Some(data),
        });
        app.dispatch_pending(None);
    };
    app.click(Role::ComboBox, "Font");
    assert!(app.has("Families") && app.has("Faces") && app.has("PixelUI · café 123"));
    set(
        &mut app,
        "Find family or style",
        Role::TextInput,
        ActionData::Value("definitely-not-an-installed-family-753".into()),
    );
    assert!(app.has("No matching fonts"));
    set(
        &mut app,
        "Find family or style",
        Role::TextInput,
        ActionData::Value("".into()),
    );
    app.click(Role::CheckBox, "Monospace");
    app.click(Role::CheckBox, "Monospace");
    set(
        &mut app,
        "Size",
        Role::SpinButton,
        ActionData::NumericValue(29.),
    );
    app.capture("font-picker-preview");
    app.press(Key::Escape);
    assert_eq!(app.combo_value("Font"), saved);
    assert_eq!(*changes.borrow(), 0);
    app.click(Role::ComboBox, "Font");
    set(
        &mut app,
        "Size",
        Role::SpinButton,
        ActionData::NumericValue(31.),
    );
    app.click(Role::Button, "Apply");
    assert!(app.combo_value("Font").ends_with("31px"));
    assert_eq!(*changes.borrow(), 1);
}

#[test]
fn asset_picker_keeps_hidden_picks_and_supports_list_grid_apply_and_cancel() {
    use accesskit::{Action, ActionData, ActionRequest, TreeId};
    use pixelui::input::Key;
    let changes = Rc::new(RefCell::new(0));
    let seen = changes.clone();
    let mut app = Gallery::observing(move |event| match event {
        DesktopEvent::Widget(WidgetMessage::AssetChanged { .. }) => *seen.borrow_mut() += 1,
        DesktopEvent::Widget(
            WidgetMessage::GridSelected { .. } | WidgetMessage::ListSelectionChanged { .. },
        ) => panic!("asset internals escaped"),
        _ => {}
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
    app.click(Role::Tab, "Canvas");
    app.click(Role::ComboBox, "Choose assets");
    app.click(Role::ListBoxOption, "Cloud brush");
    app.click(Role::Button, "Show grid");
    let cell = |app: &mut Gallery, label| {
        let tree = app.frame.accessibility_tree().unwrap();
        tree.nodes
            .into_iter()
            .find(|(_, node)| node.role() == Role::GridCell && node.label() == Some(label))
    };
    assert_eq!(
        cell(&mut app, "Cloud brush").unwrap().1.is_selected(),
        Some(true)
    );
    let query = app
        .frame
        .accessibility_tree()
        .unwrap()
        .nodes
        .into_iter()
        .find(|(_, node)| node.role() == Role::TextInput && node.label() == Some("Search assets"))
        .unwrap()
        .0;
    for text in ["moON", ""] {
        app.frame.accessibility_action(ActionRequest {
            action: Action::SetValue,
            target_tree: TreeId::ROOT,
            target_node: query,
            data: Some(ActionData::Value(text.into())),
        });
        app.dispatch_pending(None);
        assert_eq!(cell(&mut app, "Cloud brush").is_some(), text.is_empty());
        assert!(cell(&mut app, "Moon badge").is_some());
    }
    app.click(Role::Button, "All types ›");
    app.click(Role::Button, "Brush ›");
    assert!(cell(&mut app, "Cloud brush").is_none());
    let (id, _) = cell(&mut app, "Square badge").unwrap();
    let click = |app: &mut Gallery| {
        app.frame.accessibility_action(ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node: id,
            data: None,
        });
        app.dispatch_pending(None);
    };
    click(&mut app);
    assert!(app.has("2 assets · 2 selected"));
    click(&mut app);
    assert!(app.has("2 assets · 1 selected"));
    click(&mut app);
    app.capture("asset-grid-with-preview");
    assert_eq!(*changes.borrow(), 0);
    app.click(Role::Button, "Apply");
    assert_eq!(app.combo_value("Choose assets"), "2 selected");
    assert_eq!(*changes.borrow(), 1);
    app.click(Role::ComboBox, "Choose assets");
    app.click(Role::Button, "Show list");
    app.click(Role::ListBoxOption, "Square badge");
    app.press(Key::Escape);
    assert_eq!(app.combo_value("Choose assets"), "2 selected");
    assert_eq!(*changes.borrow(), 1);
}

#[test]
fn tree_picker_keeps_ancestors_in_search_and_cascade_commits_the_full_path() {
    use accesskit::{Action, ActionData, ActionRequest, TreeId};
    use pixelui::input::Key;
    let changes = Rc::new(RefCell::new(0));
    let observed = changes.clone();
    let mut app = Gallery::observing(move |event| match event {
        DesktopEvent::Widget(WidgetMessage::TreePickerChanged { .. }) => {
            *observed.borrow_mut() += 1
        }
        DesktopEvent::Widget(
            WidgetMessage::ListActivated { .. } | WidgetMessage::OutlineChanged { .. },
        ) => panic!("private tree UI event escaped"),
        _ => {}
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
    app.open_workspace("Data", "Tables & Trees");
    app.click(Role::ComboBox, "Tree pick");
    app.click(Role::TreeItem, "Project");
    assert!(
        app.nodes()
            .iter()
            .any(|node| node.label() == Some("Apply") && node.is_disabled())
    );
    let query = app
        .frame
        .accessibility_tree()
        .unwrap()
        .nodes
        .into_iter()
        .find(|(_, node)| node.label() == Some("Find in tree") && node.role() == Role::TextInput)
        .unwrap()
        .0;
    app.frame.accessibility_action(ActionRequest {
        action: Action::SetValue,
        target_tree: TreeId::ROOT,
        target_node: query,
        data: Some(ActionData::Value("lantern".into())),
    });
    app.dispatch_pending(None);
    assert!(app.has("Project") && app.has("Sprites") && app.has("Lantern PNG"));
    assert!(!app.has("Brush presets") && !app.has("Moth PNG"));
    app.click(Role::TreeItem, "Lantern PNG");
    app.capture("tree-picker-with-context");
    app.click(Role::Button, "Apply");
    assert_eq!(
        app.combo_value("Tree pick"),
        "Project / Sprites / Lantern PNG"
    );

    app.click(Role::ComboBox, "Cascade");
    app.press(Key::Down);
    app.press(Key::Enter);
    assert!(app.has("Sprites  ›"));
    app.click(Role::ListBoxOption, "Sprites  ›");
    assert!(app.has("Moth PNG"));
    app.capture("cascade-picker-leaves");
    app.click(Role::Button, "Back");
    assert!(app.has("Brush presets  ›"));
    app.press(Key::Escape);
    assert_eq!(app.combo_value("Cascade"), "No selection");
    app.click(Role::ComboBox, "Cascade");
    app.click(Role::ListBoxOption, "Project  ›");
    app.click(Role::Button, "Apply");
    assert_eq!(app.combo_value("Cascade"), "Project");
    assert_eq!(*changes.borrow(), 2);
}

#[test]
fn ranges_enforce_bounds_and_commit_one_ordered_pair_while_periods_keep_their_type() {
    use accesskit::{Action, ActionData, ActionRequest, TreeId};
    use pixelui::{
        input::Key,
        widgets::{CivilPeriod, PickerChange},
    };
    let changes = Rc::new(RefCell::new(Vec::new()));
    let observed = changes.clone();
    let mut app = Gallery::observing(move |event| {
        if let DesktopEvent::Widget(WidgetMessage::PickerChanged { change, .. }) = event {
            observed.borrow_mut().push(*change);
        }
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
    app.click(Role::Tab, "Inputs");
    app.click(Role::ComboBox, "Date range");
    assert!(
        app.nodes()
            .iter()
            .any(|node| node.role() == Role::RadioButton
                && node.label() == Some("1")
                && node.is_disabled())
    );
    let set = |app: &mut Gallery, name, role, data| {
        let tree = app.frame.accessibility_tree().unwrap();
        let (id, _) = tree
            .nodes
            .iter()
            .find(|(_, node)| node.role() == role && node.label() == Some(name))
            .unwrap();
        app.frame.accessibility_action(ActionRequest {
            action: Action::SetValue,
            target_tree: TreeId::ROOT,
            target_node: *id,
            data: Some(data),
        });
        app.dispatch_pending(None);
    };
    set(
        &mut app,
        "End",
        Role::TextInput,
        ActionData::Value("2026-12-01".into()),
    );
    assert!(
        app.nodes()
            .iter()
            .any(|node| node.label() == Some("Apply") && node.is_disabled())
    );
    app.press(Key::Escape);
    assert_eq!(app.combo_value("Date range"), "2026-12-12 – 2026-12-15");
    app.click(Role::ComboBox, "Date range");
    app.click(Role::RadioButton, "18");
    app.click(Role::RadioButton, "14");
    assert!(app.has("2026-12-14"));
    assert!(app.has("2026-12-18"));
    app.capture("date-range-preview");
    assert!(changes.borrow().is_empty());
    app.click(Role::Button, "Apply");
    assert_eq!(app.combo_value("Date range"), "2026-12-14 – 2026-12-18");
    assert!(matches!(
        changes.borrow().as_slice(),
        [PickerChange::DateRange(_)]
    ));
    app.click(Role::ComboBox, "Quarter");
    app.click(Role::ListBoxOption, "Quarter 2");
    app.click(Role::Button, "Apply");
    assert_eq!(app.combo_value("Quarter"), "2026-Q2");
    app.click(Role::ComboBox, "ISO week");
    set(
        &mut app,
        "Year",
        Role::SpinButton,
        ActionData::NumericValue(2020.),
    );
    app.capture("period-week-editor");
    app.click(Role::Button, "Apply");
    assert_eq!(app.combo_value("ISO week"), "2020-W12");
    assert!(matches!(
        changes.borrow().as_slice(),
        [
            PickerChange::DateRange(_),
            PickerChange::Period(CivilPeriod::Quarter {
                year: 2026,
                quarter: 2
            }),
            PickerChange::Period(CivilPeriod::IsoWeek {
                year: 2020,
                week: 12
            })
        ]
    ));
}

#[test]
fn number_entry_checks_precision_clamps_steps_and_normalizes_only_on_submit() {
    use accesskit::{Action, ActionData, ActionRequest, TreeId};
    use pixelui::input::Key;
    let values = Rc::new(RefCell::new(Vec::new()));
    let observed = values.clone();
    let mut app = Gallery::observing(move |event| match event {
        DesktopEvent::Widget(WidgetMessage::NumberChanged { value, .. }) => {
            observed.borrow_mut().push(*value)
        }
        DesktopEvent::Widget(WidgetMessage::TextChanged { .. }) => {
            panic!("decimal scratch edit leaked")
        }
        _ => {}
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
    app.click(Role::Tab, "Inputs");
    app.click(Role::SpinButton, "Stroke width");
    let query = app
        .frame
        .accessibility_tree()
        .unwrap()
        .nodes
        .into_iter()
        .find(|(_, node)| node.role() == Role::SpinButton && node.label() == Some("Stroke width"))
        .unwrap()
        .0;
    let action = |app: &mut Gallery, action, data| {
        app.frame.accessibility_action(ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node: query,
            data,
        });
        app.dispatch_pending(None);
    };
    let text = |app: &mut Gallery, value: &str| {
        action(app, Action::SetValue, Some(ActionData::Value(value.into())))
    };
    text(&mut app, "1.234");
    assert!(app.has("Enter a number within limits"));
    app.press(Key::Enter);
    app.press(Key::Up);
    assert!(values.borrow().is_empty());
    app.press(Key::Escape);
    assert_eq!(app.frame.editor().unwrap().text(), "1.75");
    text(&mut app, "+02.5");
    assert!(values.borrow().is_empty());
    app.press(Key::Enter);
    assert_eq!(app.frame.editor().unwrap().text(), "2.50");
    action(&mut app, Action::Increment, None);
    assert_eq!(app.frame.editor().unwrap().text(), "2.75");
    text(&mut app, "23.90");
    app.frame.preedit("拼", Some((0, 0)));
    app.press(Key::Up);
    assert_eq!(*values.borrow(), [250, 275]);
    app.frame.preedit("", None);
    app.press(Key::Up);
    app.press(Key::Up);
    assert_eq!(app.frame.editor().unwrap().text(), "24.00");
    assert_eq!(*values.borrow(), [250, 275, 2400]);
    app.capture("number-input-step-limit");
}

#[test]
fn range_slider_keeps_both_handles_reachable_and_drag_never_crosses() {
    use accesskit::{Action, ActionRequest, TreeId};
    use pixelui::input::Key;
    let pairs = Rc::new(RefCell::new(Vec::new()));
    let observed = pairs.clone();
    let mut app = Gallery::observing(move |event| {
        if let DesktopEvent::Widget(WidgetMessage::RangeSliderChanged { lower, upper, .. }) = event
        {
            observed.borrow_mut().push((*lower, *upper));
        }
    });
    app.frame
        .resize(
            ExtentPx {
                width: 1100,
                height: 900,
            },
            1.25,
        )
        .unwrap();
    app.click(Role::Tab, "Inputs");
    let grip = app.bounds("Export levels lower");
    app.click_at(PointPx {
        x: ((grip.x0 + grip.x1) / 2.) as i32,
        y: ((grip.y0 + grip.y1) / 2.) as i32,
    });
    assert!(pairs.borrow().is_empty());
    app.press(Key::Right);
    assert_eq!(*pairs.borrow(), [(25, 80)]);
    let grip = app.bounds("Export levels lower");
    app.send(Input::PointerMoved {
        position: PointPx {
            x: ((grip.x0 + grip.x1) / 2.) as i32,
            y: ((grip.y0 + grip.y1) / 2.) as i32,
        },
    });
    app.send(Input::PointerButton {
        button: PointerButton::Primary,
        phase: Phase::Pressed,
    });
    app.send(Input::PointerMoved {
        position: PointPx { x: 1050, y: 850 },
    });
    app.send(Input::PointerButton {
        button: PointerButton::Primary,
        phase: Phase::Released,
    });
    assert_eq!(*pairs.borrow(), [(25, 80), (65, 80)]);
    let tree = app.frame.accessibility_tree().unwrap();
    let (upper, ax) = tree
        .nodes
        .into_iter()
        .find(|(_, n)| n.role() == Role::Slider && n.label() == Some("Export levels upper"))
        .unwrap();
    assert_eq!(ax.min_numeric_value(), Some(80.));
    app.frame.accessibility_action(ActionRequest {
        action: Action::Increment,
        target_tree: TreeId::ROOT,
        target_node: upper,
        data: None,
    });
    app.dispatch_pending(None);
    assert_eq!(*pairs.borrow(), [(25, 80), (65, 80), (65, 85)]);
    app.capture("range-slider-independent-handles");
}

#[test]
fn command_palette_filters_keywords_and_invokes_once_per_open() {
    use pixelui::{
        controls::ControlId,
        input::{Key, Shortcut},
    };
    let commands = Rc::new(RefCell::new(Vec::new()));
    let observed = commands.clone();
    let mut app = Gallery::observing(move |event| {
        if let DesktopEvent::Widget(WidgetMessage::CommandInvoked { id, .. }) = event {
            observed.borrow_mut().push(*id);
        }
    });
    app.frame
        .resize(
            ExtentPx {
                width: 826,
                height: 475,
            },
            1.,
        )
        .unwrap();
    app.open_workspace("Inputs", "Text & Forms");
    let opener = Key::Command(Shortcut::new('K', false).unwrap());
    app.press(opener);
    assert!(app.has("Search commands"));
    let disabled = app
        .nodes()
        .into_iter()
        .find(|node| {
            node.label()
                .is_some_and(|s| s.starts_with("Publish search"))
        })
        .unwrap();
    assert!(disabled.is_disabled());
    assert!(disabled.label().unwrap().ends_with("Shift+P"));
    app.capture("command-palette");
    app.frame.commit("share");
    app.press(Key::Enter);
    assert!(app.has("Search commands"));
    assert!(commands.borrow().is_empty());
    app.press(Key::Escape);
    assert!(!app.has("Search commands"));
    app.press(opener);
    app.frame.commit("counter");
    assert!(app.has("Reset submissions"));
    assert!(!app.has("Clear search"));
    app.frame.preedit("拼", Some((0, 0)));
    app.press(Key::Enter);
    assert!(commands.borrow().is_empty());
    app.frame.preedit("", None);
    app.press(Key::Enter);
    assert!(!app.has("Search commands"));
    assert_eq!(*commands.borrow(), [ControlId(4003)]);
    app.press(opener);
    assert_eq!(app.frame.editor().unwrap().text(), "");
    app.click(Role::ListBoxOption, "Reset submissions");
    assert_eq!(*commands.borrow(), [ControlId(4003), ControlId(4003)]);
}

#[test]
fn symbol_picker_keeps_unicode_sequences_intact_and_leaves_ime_and_undo_to_the_editor() {
    use accesskit::{Action, ActionRequest, TreeId};
    use pixelui::{input::Key, text::Edit};
    let mut app = Gallery::new();
    app.frame
        .resize(
            ExtentPx {
                width: 1000,
                height: 700,
            },
            1.,
        )
        .unwrap();
    app.open_workspace("Inputs", "Text & Forms");
    app.click(Role::SearchInput, "Search");
    let initial = app.frame.editor().unwrap().text().to_string();
    let trigger = "Insert symbol into search";
    app.frame.preedit("拼", Some((0, 0)));
    app.click(Role::Button, trigger);
    assert!(!app.has("Search symbols"));
    assert!(app.frame.editor().unwrap().is_composing());
    app.frame.preedit("", None);
    app.click(Role::Button, trigger);
    assert!(app.has("Search symbols"));
    app.frame.commit("coder");
    assert!(!app.has("Right arrow"));
    let grid = app
        .frame
        .accessibility_tree()
        .unwrap()
        .nodes
        .into_iter()
        .find(|(_, node)| node.role() == Role::Grid && node.label() == Some("Symbols"))
        .unwrap()
        .0;
    app.frame.accessibility_action(ActionRequest {
        action: Action::Focus,
        target_tree: TreeId::ROOT,
        target_node: grid,
        data: None,
    });
    app.press(Key::Right);
    app.press(Key::Enter);
    app.capture("symbol-picker");
    app.click(Role::Button, "Insert");
    let inserted = app.frame.editor().unwrap().text().to_owned();
    assert_eq!(inserted.matches("👩‍💻").count(), 1);
    assert_eq!(inserted.len(), initial.len() + "👩‍💻".len());
    assert!(app.frame.edit(Edit::Undo).unwrap());
    assert_eq!(app.frame.editor().unwrap().text(), initial);
    app.click(Role::Button, trigger);
    app.click(Role::Button, "Show recent");
    assert!(app.has("Technologist"));
    assert!(!app.has("Right arrow"));
    app.press(Key::Escape);
    assert!(!app.has("Search symbols"));
    app.click(Role::SearchInput, "Search");
    assert_eq!(app.frame.editor().unwrap().text(), initial);
}

#[test]
fn shortcut_recorder_suppresses_commands_rejects_conflicts_and_clears_binding() {
    use pixelui::input::{Key, Shortcut};
    let changes = Rc::new(RefCell::new(Vec::new()));
    let observed = changes.clone();
    let mut app = Gallery::observing(move |event| {
        if let DesktopEvent::Widget(WidgetMessage::ShortcutChanged { shortcut, .. }) = event {
            observed.borrow_mut().push(*shortcut);
        }
    });
    app.frame
        .resize(
            ExtentPx {
                width: 1100,
                height: 740,
            },
            1.,
        )
        .unwrap();
    app.open_workspace("Inputs", "Text & Forms");
    let primary = if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    };
    let l = format!("Clear query: {primary}+L");
    let u = format!("Clear query: {primary}+Shift+U");
    let replacement = Shortcut::new('U', true).unwrap();
    let palette = Key::Command(Shortcut::new('K', false).unwrap());
    app.click(Role::Button, &l);
    app.press(palette);
    assert!(app.has("Shortcut in use · try another"));
    assert!(!app.has("Search commands"));
    app.capture("shortcut-recorder-conflict");
    app.press(Key::Escape);
    assert!(app.has(&l));
    app.click(Role::Button, &l);
    app.press(Key::Command(replacement));
    assert!(app.has(&u));
    assert!(
        app.frame.editor().is_none(),
        "recording never triggers Clear query"
    );
    assert_eq!(*changes.borrow(), [Some(replacement)]);
    app.press(Key::Command(replacement));
    assert_eq!(app.frame.editor().unwrap().text(), "");
    app.click(Role::Button, "Clear shortcut");
    assert!(app.has("Clear query: None"));
    app.press(Key::Command(replacement));
    assert!(app.frame.editor().is_none());
    assert_eq!(*changes.borrow(), [Some(replacement), None]);
    app.click(Role::Button, "Clear query: None");
    app.click(Role::SearchInput, "Search");
    app.press(palette);
    assert!(
        app.has("Search commands"),
        "recording must end on focus loss"
    );
}

#[test]
fn time_zone_picker_searches_regions_without_changing_the_civil_time() {
    use pixelui::input::Key;
    let mut app = Gallery::new();
    app.frame
        .resize(
            ExtentPx {
                width: 1000,
                height: 680,
            },
            1.,
        )
        .unwrap();
    app.click(Role::Tab, "Inputs");
    let civil = app.combo_value("Date & time");
    assert_eq!(app.combo_value("Time zone"), "Europe/London");
    app.click(Role::ComboBox, "Time zone");
    app.frame.commit("tokyo");
    assert!(app.has("Asia/Tokyo"));
    app.capture("iana-time-zone");
    app.press(Key::Enter);
    assert_eq!(app.combo_value("Time zone"), "Asia/Tokyo");
    assert_eq!(app.combo_value("Date & time"), civil);
    assert!(app.has("One UTC instant · 2026e"));
}

#[test]
fn gradient_preview_is_private_and_stop_edits_apply_atomically() {
    use accesskit::{Action, ActionData, ActionRequest, TreeId};
    let changes = Rc::new(RefCell::new(Vec::new()));
    let observed = changes.clone();
    let mut app = Gallery::observing(move |event| match event {
        DesktopEvent::Widget(WidgetMessage::GradientChanged { node }) => {
            observed.borrow_mut().push(*node)
        }
        DesktopEvent::Widget(WidgetMessage::PickerChanged { .. }) => {
            panic!("a gradient emitted an ordinary color edit")
        }
        _ => {}
    });
    app.frame
        .resize(
            ExtentPx {
                width: 1024,
                height: 820,
            },
            1.,
        )
        .unwrap();
    app.click(Role::Tab, "Canvas");
    assert_eq!(app.combo_value("Gradient"), "2 stops");
    app.click(Role::ComboBox, "Gradient");
    app.click(Role::Button, "Add stop");
    assert!(app.has("Stop 2 of 3 · 50.0%"));
    let set = |app: &mut Gallery, name: &str, value: f64| {
        let node = app
            .frame
            .accessibility_tree()
            .unwrap()
            .nodes
            .into_iter()
            .find(|(_, widget)| widget.role() == Role::Slider && widget.label() == Some(name))
            .unwrap()
            .0;
        app.frame.accessibility_action(ActionRequest {
            action: Action::SetValue,
            target_tree: TreeId::ROOT,
            target_node: node,
            data: Some(ActionData::NumericValue(value)),
        });
        app.dispatch_pending(None);
    };
    set(&mut app, "Stop offset", 622.);
    set(&mut app, "Opacity", 33.);
    assert!(app.has("Stop 2 of 3 · 62.2%"));
    assert!(changes.borrow().is_empty());
    app.capture("gradient-stop-editor");
    app.click(Role::Button, "Apply");
    assert_eq!(app.combo_value("Gradient"), "3 stops");
    assert_eq!(changes.borrow().len(), 1);
    app.click(Role::ComboBox, "Gradient");
    let opacity = app
        .nodes()
        .into_iter()
        .find(|w| w.role() == Role::Slider && w.label() == Some("Opacity"))
        .unwrap();
    assert_eq!(opacity.numeric_value(), Some(33.));
    app.click(Role::Button, "Remove");
    app.click(Role::Button, "Cancel");
    assert_eq!(app.combo_value("Gradient"), "3 stops");
    assert_eq!(changes.borrow().len(), 1);
}

#[test]
fn offscreen_gallery_reports_screen_sampling_unavailable_without_a_fake_color() {
    let mut app = Gallery::new();
    app.frame
        .resize(
            ExtentPx {
                width: 970,
                height: 650,
            },
            1.,
        )
        .unwrap();
    app.click(Role::Tab, "Desktop");
    app.click(Role::Button, "Sample screen");
    assert!(app.has("Screen sampling unavailable in this shell"));
    assert!(!app.nodes().iter().any(|node| {
        node.label()
            .is_some_and(|text| text.starts_with("Screen color: #"))
    }));
}

#[test]
fn editable_civil_fields_enforce_limits_and_commit_a_single_pair() {
    use accesskit::{Action, ActionData, ActionRequest, TreeId};
    use pixelui::{input::Key, text::Edit, widgets::PickerChange};
    let events = Rc::new(RefCell::new(Vec::new()));
    let observed = events.clone();
    let mut app = Gallery::observing(move |event| match event {
        DesktopEvent::Widget(WidgetMessage::PickerChanged { change, .. }) => {
            observed.borrow_mut().push(*change)
        }
        DesktopEvent::Widget(WidgetMessage::TextChanged { .. }) => {
            panic!("civil scratch field leaked")
        }
        _ => {}
    });
    app.frame
        .resize(
            ExtentPx {
                width: 1100,
                height: 770,
            },
            1.,
        )
        .unwrap();
    app.click(Role::Tab, "Inputs");
    let replace = |app: &mut Gallery, label: &str, text: &str| {
        let id = app
            .frame
            .accessibility_tree()
            .unwrap()
            .nodes
            .into_iter()
            .find(|(_, node)| node.role() == Role::TextInput && node.label() == Some(label))
            .unwrap()
            .0;
        app.frame.accessibility_action(ActionRequest {
            action: Action::SetValue,
            target_tree: TreeId::ROOT,
            target_node: id,
            data: Some(ActionData::Value(text.into())),
        });
        app.dispatch_pending(None);
    };
    app.click(Role::ComboBox, "Schedule");
    assert_eq!(app.frame.editor().unwrap().text(), "2026-12-15");
    let day = app
        .nodes()
        .into_iter()
        .find(|node| node.role() == Role::RadioButton && node.label() == Some("16"))
        .unwrap();
    assert!(day.is_disabled());
    replace(&mut app, "Date YYYY-MM-DD", "2026-12-16");
    assert!(app.has("Choose an allowed date (YYYY-MM-DD)"));
    app.press(Key::Enter);
    assert!(events.borrow().is_empty());
    replace(&mut app, "Browse YYYY-MM", "2027-01");
    app.click(Role::Button, "Go");
    assert!(app.has("2027-01"));
    assert!(events.borrow().is_empty());
    replace(&mut app, "Date YYYY-MM-DD", "2027-01-03");
    replace(&mut app, "Time HH:MM", "18:01");
    assert!(app.has("Enter an allowed time (HH:MM)"));
    app.click(Role::Button, "Apply");
    assert!(events.borrow().is_empty());
    replace(&mut app, "Time HH:MM", "08:30");
    app.click(Role::TextInput, "Time HH:MM");
    app.frame.preedit("拼", Some((0, 0)));
    app.press(Key::Enter);
    assert!(events.borrow().is_empty());
    app.frame.preedit("", None);
    app.capture("civil-editor-direct-entry");
    app.press(Key::Enter);
    assert_eq!(app.combo_value("Schedule"), "2027-01-03 08:30");
    assert!(matches!(
        events.borrow().as_slice(),
        [PickerChange::DateTime { .. }]
    ));
    app.click(Role::ComboBox, "Exact time");
    replace(&mut app, "Time HH:MM", "00:00");
    app.press(Key::Escape);
    assert_eq!(app.combo_value("Exact time"), "09:00");
    app.click(Role::ComboBox, "Exact time");
    assert!(
        !app.frame.edit(Edit::Undo).unwrap(),
        "cancelled scratch text must not survive reopening"
    );
    replace(&mut app, "Time HH:MM", "18:00");
    app.press(Key::Enter);
    assert_eq!(app.combo_value("Exact time"), "18:00");
    app.click(Role::ComboBox, "Exact date");
    replace(&mut app, "Date YYYY-MM-DD", "2027-02-16");
    app.press(Key::Enter);
    assert!(app.has("Choose an allowed date (YYYY-MM-DD)"));
    replace(&mut app, "Date YYYY-MM-DD", "2027-02-15");
    app.press(Key::Enter);
    assert_eq!(app.combo_value("Exact date"), "2027-02-15");
    assert!(matches!(
        events.borrow().as_slice(),
        [
            PickerChange::DateTime { .. },
            PickerChange::Time(_),
            PickerChange::Date(_)
        ]
    ));
}
