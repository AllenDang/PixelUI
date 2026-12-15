//! Drive the real independent consumer assembly and handlers without an OS window.
#![cfg(all(
    any(target_os = "macos", target_os = "linux"),
    feature = "macos-native-shell-experiment",
    feature = "desktop-services",
    feature = "accessibility"
))]

#[path = "api_consumers_offscreen/harness.rs"]
mod harness;
#[path = "../tools/api-consumers/workspace.rs"]
mod workspace;

use accesskit::Role;
use harness::*;
use pixelui::{
    desktop::{DesktopAccess, DesktopEvent, NativeDesktopHost},
    input::{Input, Phase},
    scene::{PointPx, Scene},
    widgets::{RowKey, SortDirection, WidgetMessage, Widgets},
};
use std::{cell::RefCell, rc::Rc};

// Build the exact launch functions but never call them from these tests.
const _: fn() -> Result<(), Box<dyn std::error::Error>> = workspace::main;

fn dispatch(host: &mut NativeDesktopHost, frame: &mut pixelui::desktop::NativeWidgetFrame) {
    #[cfg(target_os = "macos")]
    {
        let outcome = host.dispatch_appkit(frame, None, &mut NoClipboard).unwrap();
        assert!(outcome.window.is_none() && outcome.sheet.is_none());
    }
    #[cfg(target_os = "linux")]
    assert!(
        host.dispatch_wayland(frame, None, None, |_| panic!("unexpected chooser"))
            .unwrap()
            .is_none()
    );
}

// Read the rendered table's retained row order, selection, and identities.
fn table_rows(
    frame: &mut pixelui::desktop::NativeWidgetFrame,
) -> Vec<(String, accesskit::NodeId, bool)> {
    let tree = frame.accessibility_tree().unwrap();
    let get = |id| &tree.nodes.iter().find(|(key, _)| *key == id).unwrap().1;
    let table = tree
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::Table)
        .unwrap();
    table
        .1
        .children()
        .iter()
        .filter_map(|&id| {
            let row = get(id);
            let first = get(*row.children().first()?);
            (first.role() == Role::Cell).then(|| {
                (
                    first.value().unwrap().to_owned(),
                    id,
                    row.is_selected().unwrap(),
                )
            })
        })
        .collect()
}

#[test]
fn workspace_more_refreshes_once_then_pointer_drag_moves_the_actual_table_pane() {
    let (window, app) = workspace::build().unwrap();
    let trace = Rc::new(RefCell::new(Vec::new()));
    let seen = trace.clone();
    let callback =
        move |event, scene: &mut Scene, widgets: &mut Widgets, _: &mut DesktopAccess<'_>| {
            if let DesktopEvent::Widget(message) = event {
                app.event(message, scene, widgets)?;
                seen.borrow_mut().push(message);
            }
            Ok(())
        };
    let (mut host, mut frames) =
        NativeDesktopHost::initial_windows(vec![window], Box::new(callback)).unwrap();
    let mut frame = frames.next().unwrap();
    resize(&mut frame, 420);
    send(&mut frame, Input::WindowFocused { focused: true });
    assert!(find(&mut frame, |n| n.label() == Some("More")).is_none());
    let quantity_two = |frame: &mut _| {
        find(frame, |n| {
            n.role() == Role::Cell && n.value() == Some("数量2")
        })
        .unwrap()
    };
    let header = |frame: &mut _| {
        find(frame, |n| {
            n.role() == Role::ColumnHeader && n.label() == Some("Quantity")
        })
        .unwrap()
    };
    let original = table_rows(&mut frame);
    assert_eq!(original.len(), 2);
    assert_eq!(original[0].0, "数量2");
    assert!(!original.iter().any(|(_, _, selected)| *selected));
    let row_id = original[0].1;
    let cell = center(quantity_two(&mut frame));
    click(&mut frame, cell);
    dispatch(&mut host, &mut frame);
    assert_eq!(table_rows(&mut frame)[0], ("数量2".into(), row_id, true));
    for direction in [
        accesskit::SortDirection::Ascending,
        accesskit::SortDirection::Descending,
    ] {
        let by_quantity = center(header(&mut frame));
        click(&mut frame, by_quantity);
        dispatch(&mut host, &mut frame);
        assert_eq!(header(&mut frame).sort_direction(), Some(direction));
    }
    let sorted = table_rows(&mut frame);
    assert_eq!(sorted[0], ("数量10".into(), original[1].1, false));
    assert_eq!(sorted[1], ("数量2".into(), row_id, true));
    resize(&mut frame, 160);
    let more = center(find(&mut frame, |n| n.label() == Some("More")).unwrap());
    click(&mut frame, more);
    let refresh = center(
        find(&mut frame, |n| {
            n.role() == Role::MenuItem && n.label() == Some("Refresh")
        })
        .unwrap(),
    );
    click(&mut frame, refresh);
    dispatch(&mut host, &mut frame);
    dispatch(&mut host, &mut frame);
    assert_eq!(
        trace
            .borrow()
            .iter()
            .filter(|event| matches!(event, WidgetMessage::Control(_)))
            .count(),
        1
    );
    let refreshed = table_rows(&mut frame);
    let labels: Vec<_> = refreshed
        .iter()
        .map(|(label, _, _)| label.as_str())
        .collect();
    assert_eq!(labels, ["数量100", "数量10", "数量2"]);
    // Key 100 changed its label; the newly inserted key 300 took the old label.
    assert_eq!(refreshed[0].1, original[1].1);
    assert_ne!(refreshed[1].1, original[1].1);
    assert_eq!(refreshed[2], ("数量2".into(), row_id, true));
    assert!(!refreshed[..2].iter().any(|(_, _, selected)| *selected));
    let selections: Vec<_> = trace
        .borrow()
        .iter()
        .filter_map(|event| match event {
            WidgetMessage::TableSelected { row, .. } => Some(*row),
            _ => None,
        })
        .collect();
    assert_eq!(selections, [RowKey(200)]);
    let sorts: Vec<_> = trace
        .borrow()
        .iter()
        .filter_map(|event| match event {
            WidgetMessage::TableSorted { sort, .. } => Some(sort.direction),
            _ => None,
        })
        .collect();
    assert_eq!(sorts, [SortDirection::Ascending, SortDirection::Descending]);

    resize(&mut frame, 400);
    let before = find(&mut frame, |n| n.role() == Role::Table)
        .unwrap()
        .bounds()
        .unwrap()
        .x0;
    let grip = center(find(&mut frame, |n| n.role() == Role::Splitter).unwrap());
    move_to(&mut frame, grip);
    primary(&mut frame, Phase::Pressed);
    move_to(
        &mut frame,
        PointPx {
            x: grip.x + 25,
            ..grip
        },
    );
    dispatch(&mut host, &mut frame);
    primary(&mut frame, Phase::Released);
    resize(&mut frame, 400);
    assert_eq!(
        trace
            .borrow()
            .iter()
            .filter(|event| matches!(event, WidgetMessage::SplitChanged { .. }))
            .count(),
        1
    );
    let after = find(&mut frame, |n| n.role() == Role::Table)
        .unwrap()
        .bounds()
        .unwrap()
        .x0;
    assert_eq!(after - before, 25.);
    assert!(
        find(&mut frame, |n| n
            .value()
            .is_some_and(|text| text.starts_with("Split ")))
        .is_some()
    );
}
