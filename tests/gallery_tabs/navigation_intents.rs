//! Geometry and deadline behavior through the retained Gallery host.
use super::Gallery;
use accesskit::{Action, ActionRequest, Node, NodeId, Role, TreeId};
use pixelui::{
    input::{Input, Key},
    raster::ExtentPx,
    scene::{FocusDirection, PointPx},
};
use std::time::{Duration, Instant};

const ORIGIN: &str = "Origin (0, 0)                Midpoint                 Right edge";

fn two_axis_view(app: &mut Gallery) -> (NodeId, Node) {
    let mut candidates = app
        .frame
        .accessibility_tree()
        .unwrap()
        .nodes
        .into_iter()
        .filter(|(_, n)| {
            n.role() == Role::ScrollView
                && n.scroll_x_max().unwrap_or(0.) > 0.
                && n.scroll_y_max().unwrap_or(0.) > 0.
        });
    let area = candidates.next().expect("the two-axis viewport");
    assert!(
        candidates.next().is_none(),
        "target the specific two-axis viewport"
    );
    area
}

fn scroll_offsets(app: &mut Gallery) -> (f64, f64) {
    let (_, view) = two_axis_view(app);
    (view.scroll_x().unwrap(), view.scroll_y().unwrap())
}

fn paint(app: &mut Gallery, size: ExtentPx) -> Vec<u32> {
    let mut pixels = Vec::new();
    app.frame
        .submit(None, |extent, words, _| {
            assert_eq!(extent, size);
            pixels.extend_from_slice(words);
            Ok(())
        })
        .unwrap();
    assert_eq!(
        pixels.len(),
        size.width as usize * size.height as usize,
        "expected a full raster from the submit callback"
    );
    pixels
}

#[test]
fn navigation_wheel_moves_both_axes_of_the_same_clipped_scroll_area() {
    let mut app = Gallery::new();
    let size = ExtentPx {
        width: 426,
        height: 350,
    };
    app.frame.resize(size, 1.).unwrap();
    app.open_workspace("Data", "Tiles & Scroll");
    assert_eq!(scroll_offsets(&mut app), (0., 0.));
    let viewport = two_axis_view(&mut app).1.bounds().unwrap();
    let label = app.bounds(ORIGIN);
    app.send(Input::PointerMoved {
        position: PointPx {
            x: ((viewport.x0 + viewport.x1) / 2.) as i32,
            y: viewport.y0 as i32 + 5,
        },
    });
    let before = paint(&mut app, size);
    let wheel = |app: &mut Gallery, dx, dy| {
        app.send(Input::Scroll {
            delta_x_px: dx,
            delta_y_px: dy,
        })
    };
    const DX: i32 = 56;
    wheel(&mut app, DX, 0);
    assert_eq!(scroll_offsets(&mut app), (f64::from(DX), 0.));
    let after = paint(&mut app, size);
    // Sample inside the label's clipped region, away from scrollbars. The
    // content must translate, not merely change a reported AX offset.
    let stride = size.width as usize;
    let mut changed = false;
    for y in label.y0 as usize..(label.y1 as usize).min(viewport.y1 as usize - 12) {
        for x in label.x0 as usize..label.x1 as usize - DX as usize - 12 {
            let offset = y * stride + x;
            assert_eq!(after[offset], before[offset + DX as usize]);
            changed |= after[offset] != before[offset];
        }
    }
    assert!(
        changed,
        "horizontal scrolling must move actual label pixels"
    );

    wheel(&mut app, 0, 50);
    assert_eq!(scroll_offsets(&mut app), (f64::from(DX), 50.));
    // Apply retained arrangement before inspecting the children's new clips.
    app.frame.submit(None, |_, _, _| Ok(())).unwrap();
    assert!(!app.has(ORIGIN));
    assert!(app.has("Below the fold · Y 240"));
    wheel(&mut app, -DX, -50);
    assert_eq!(scroll_offsets(&mut app), (0., 0.));
    assert_eq!(paint(&mut app, size), before);
    assert!(app.has(ORIGIN));
}

#[test]
fn navigation_arrow_and_ax_line_scroll_move_the_same_clipped_content() {
    let size = ExtentPx {
        width: 533,
        height: 438,
    };
    let prepare = || {
        let mut app = Gallery::new();
        app.frame.resize(size, 1.25).unwrap();
        app.open_workspace("Data", "Tiles & Scroll");
        let (id, view) = two_axis_view(&mut app);
        let bounds = view.bounds().unwrap();
        app.click_at(PointPx {
            x: ((bounds.x0 + bounds.x1) / 2.) as i32,
            y: bounds.y0 as i32 + 5,
        });
        assert_eq!(app.frame.accessibility_tree().unwrap().focus, id);
        assert_eq!(scroll_offsets(&mut app), (0., 0.));
        (app, id)
    };
    let (mut keys, key_view) = prepare();
    let (mut ax, ax_view) = prepare();
    let mut previous = paint(&mut keys, size);
    assert_eq!(paint(&mut ax, size), previous);
    let original_clip = keys.bounds(ORIGIN);
    // 18 logical pixels at 1.25× rounds to 23 physical pixels.
    for (key, action, expected) in [
        (Key::Right, Action::ScrollRight, (23., 0.)),
        (Key::Down, Action::ScrollDown, (23., 23.)),
    ] {
        keys.press(key);
        assert!(two_axis_view(&mut ax).1.supports_action(action));
        ax.frame.accessibility_action(ActionRequest {
            action,
            target_node: ax_view,
            target_tree: TreeId::ROOT,
            data: None,
        });
        ax.dispatch_pending(None);
        assert_eq!(scroll_offsets(&mut keys), expected, "arrow {key:?}");
        assert_eq!(scroll_offsets(&mut ax), expected, "AX {action:?}");
        let painted = paint(&mut keys, size);
        assert!(
            painted != previous,
            "scrolling should repaint moved content"
        );
        assert!(
            paint(&mut ax, size) == painted,
            "arrow and AX should arrange and paint identically"
        );
        previous = painted;
        let clip = keys.bounds(ORIGIN);
        assert_eq!(ax.bounds(ORIGIN), clip);
        assert_eq!(
            clip.y0, original_clip.y0,
            "the part scrolled above the viewport must be clipped"
        );
        assert_eq!(clip.y1, original_clip.y1 - expected.1);
        assert_eq!(keys.frame.accessibility_tree().unwrap().focus, key_view);
        assert_eq!(ax.frame.accessibility_tree().unwrap().focus, ax_view);
    }
}

fn commands_gallery() -> Gallery {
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
    app.open_workspace("Interface", "Menus");
    app
}

fn tooltip(app: &mut Gallery) -> bool {
    app.nodes()
        .into_iter()
        .any(|node| node.role() == Role::Tooltip && node.label() == Some("Asks before resetting"))
}

fn hover_reset(app: &mut Gallery) -> (Instant, Instant) {
    let reset = app.bounds("Reset");
    let start = Instant::now();
    app.send(Input::PointerMoved {
        position: PointPx {
            x: ((reset.x0 + reset.x1) / 2.) as i32,
            y: ((reset.y0 + reset.y1) / 2.) as i32,
        },
    });
    let (deadline, changed) = app.frame.tick(start, true);
    assert!(!changed && !tooltip(app));
    (start, deadline.expect("hover schedules a tooltip"))
}

#[test]
fn leaving_reset_cancels_the_pending_tooltip_before_it_appears() {
    let mut app = commands_gallery();
    let (_, canceled) = hover_reset(&mut app);
    app.send(Input::PointerLeft);
    assert_eq!(app.frame.tick(canceled, true), (None, false));
    assert!(!tooltip(&mut app));
}

#[test]
fn reset_tooltip_uses_retained_deadline_keyboard_help_and_focus_loss() {
    let mut app = commands_gallery();
    let (start, due) = hover_reset(&mut app);
    assert!(
        due >= start + Duration::from_millis(500),
        "hover gives a user time to pass over Reset"
    );
    assert_eq!(
        app.frame.tick(due - Duration::from_nanos(1), true),
        (Some(due), false)
    );
    assert!(!tooltip(&mut app));
    assert_eq!(app.frame.tick(due, true), (None, true));
    assert!(tooltip(&mut app));
    assert_eq!(
        app.frame.tick(due + Duration::from_millis(1), true),
        (None, false)
    );
    app.send(Input::PointerLeft);
    assert!(!tooltip(&mut app));

    let reset_focused = |app: &mut Gallery| {
        let tree = app.frame.accessibility_tree().unwrap();
        tree.nodes
            .into_iter()
            .any(|(id, node)| id == tree.focus && node.label() == Some("Reset"))
    };
    for _ in 0..24 {
        if reset_focused(&mut app) {
            break;
        }
        app.press(Key::Tab(FocusDirection::Forward));
    }
    assert!(reset_focused(&mut app));
    app.press(Key::Help);
    assert_eq!(app.frame.tick(Instant::now(), true), (None, true));
    assert!(tooltip(&mut app));
    assert!(reset_focused(&mut app));
    app.send(Input::WindowFocused { focused: false });
    assert!(!tooltip(&mut app));
    assert_eq!(
        app.frame.tick(due + Duration::from_secs(1), true),
        (None, false)
    );
}

#[test]
fn navigation_moves_the_selected_file_to_the_end_without_changing_its_identity() {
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
    app.open_workspace("Interface", "Tabs & Pages");
    app.click(Role::Button, "Open details");
    let files = |app: &mut Gallery| {
        let tree = app.frame.accessibility_tree().unwrap();
        let list = tree
            .nodes
            .iter()
            .find(|(_, n)| n.role() == Role::ListBox)
            .unwrap();
        list.1
            .children()
            .iter()
            .filter_map(|&id| {
                let row = &tree.nodes.iter().find(|(key, _)| *key == id).unwrap().1;
                (row.role() == Role::ListBoxOption).then(|| {
                    (
                        id,
                        row.label().unwrap().to_owned(),
                        row.is_selected().unwrap(),
                    )
                })
            })
            .collect::<Vec<_>>()
    };
    let initial = files(&mut app);
    let id = initial[0].0;
    assert_eq!(initial[0], (id, "FILE 0001".into(), false));
    app.click(Role::ListBoxOption, "FILE 0001");
    assert!(app.has("2048 files · 1 selected"));
    assert_eq!(files(&mut app)[0], (id, "FILE 0001".into(), true));
    app.click(Role::Button, "Move to end");
    assert!(app.has("Moved FILE 0001 to end"));
    let top = files(&mut app);
    assert_eq!(top[0].1, "FILE 0002");
    assert!(!top.iter().any(|(row, _, selected)| *row == id || *selected));

    let list = app
        .nodes()
        .into_iter()
        .find(|n| n.role() == Role::ListBox)
        .unwrap();
    let max = list.scroll_y_max().unwrap();
    let offset = list.scroll_y().unwrap();
    let row = app.bounds("FILE 0002");
    app.send(Input::PointerMoved {
        position: PointPx {
            x: ((row.x0 + row.x1) / 2.) as i32,
            y: ((row.y0 + row.y1) / 2.) as i32,
        },
    });
    app.send(Input::Scroll {
        delta_x_px: 0,
        delta_y_px: (max - offset) as i32,
    });
    let bottom = files(&mut app);
    assert_eq!(bottom.last().unwrap(), &(id, "FILE 0001".into(), true));
    assert_eq!(bottom[bottom.len() - 2].1, "FILE 2048");
}

#[test]
fn settings_form_keeps_advanced_controls_grouped_and_preserves_their_values() {
    use accesskit::{NodeId, Toggled};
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
    app.open_workspace("Interface", "Tabs & Pages");
    app.click(Role::Tab, "Settings");
    let snapshot = |app: &mut Gallery| {
        let tree = app.frame.accessibility_tree().unwrap();
        let get = |id: NodeId| &tree.nodes.iter().find(|(key, _)| *key == id).unwrap().1;
        let (form_id, form) = tree
            .nodes
            .iter()
            .find(|(_, n)| n.role() == Role::Form)
            .expect("Settings has a form");
        let disclosure = form
            .children()
            .iter()
            .copied()
            .map(get)
            .find(|n| {
                n.role() == Role::DisclosureTriangle && n.label() == Some("Advanced settings")
            })
            .unwrap();
        let groups: Vec<_> = form
            .children()
            .iter()
            .copied()
            .filter(|&id| get(id).role() == Role::Group)
            .collect();
        assert!(groups.len() <= 1);
        let options: Vec<_> = groups
            .first()
            .map(|&id| get(id).children())
            .unwrap_or_default()
            .iter()
            .copied()
            .map(|id| {
                let node = get(id);
                assert_eq!(node.role(), Role::CheckBox);
                (
                    id,
                    node.label().unwrap().to_owned(),
                    node.toggled().unwrap(),
                )
            })
            .collect();
        (
            *form_id,
            disclosure.is_expanded(),
            groups.first().copied(),
            options,
        )
    };

    let (form, expanded, group, initial) = snapshot(&mut app);
    assert_eq!(expanded, Some(true));
    let group = group.expect("expanded Settings has an advanced group");
    assert_eq!(initial.len(), 2);
    assert_eq!(
        (initial[0].1.as_str(), initial[0].2),
        ("Snap to grid", Toggled::True)
    );
    assert_eq!(
        (initial[1].1.as_str(), initial[1].2),
        ("Show hints", Toggled::True)
    );
    app.click(Role::CheckBox, "Snap to grid");
    app.click(Role::DisclosureTriangle, "Advanced settings");
    assert_eq!(snapshot(&mut app), (form, Some(false), None, vec![]));
    assert!(
        !app.frame
            .accessibility_tree()
            .unwrap()
            .nodes
            .iter()
            .any(|(id, _)| *id == group)
    );
    assert!(!app.has("Snap to grid") && !app.has("Show hints"));

    app.click(Role::DisclosureTriangle, "Advanced settings");
    let (id, expanded, restored_group, restored) = snapshot(&mut app);
    assert_eq!(
        (id, expanded, restored_group),
        (form, Some(true), Some(group))
    );
    let mut expected = initial;
    expected[0].2 = Toggled::False;
    assert_eq!(restored, expected);
}
