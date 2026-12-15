//! Exercise the public catalog consumer through retained input and its real handler.
#![cfg(all(
    target_os = "macos",
    feature = "macos-native-shell-experiment",
    feature = "desktop-services",
    feature = "accessibility"
))]

#[path = "../tools/api-consumers/catalog.rs"]
mod catalog;
#[path = "api_consumers_offscreen/harness.rs"]
mod harness;

use accesskit::Role;
use harness::*;
use pixelui::{
    desktop::{DesktopAccess, DesktopEvent, NativeDesktopHost},
    input::Input,
    scene::Scene,
    widgets::{RowKey, WidgetMessage, Widgets},
};
use std::{cell::RefCell, rc::Rc};

const _: fn() -> Result<(), Box<dyn std::error::Error>> = catalog::main;

#[test]
fn catalog_keeps_the_selected_key_through_resize_refresh_and_page_round_trip() {
    let (window, mut app) = catalog::build().unwrap();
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
    let columns = |frame: &mut _| {
        find(frame, |n| n.role() == Role::Grid)
            .unwrap()
            .column_count()
            .unwrap()
    };
    assert!(columns(&mut frame) >= 3);
    let jade = |frame: &mut _| {
        find(frame, |n| {
            n.role() == Role::GridCell && n.label() == Some("Jade")
        })
        .unwrap()
    };
    let click_label = |frame: &mut _, label| {
        let p = center(find(frame, |n| n.label() == Some(label)).unwrap());
        click(frame, p);
    };
    let place = center(jade(&mut frame));
    click(&mut frame, place);
    host.dispatch_appkit(&mut frame, None, &mut NoClipboard)
        .unwrap();
    assert_eq!(jade(&mut frame).is_selected(), Some(true));
    assert_eq!(jade(&mut frame).column_index(), Some(2));
    let active_tile = |frame: &mut _| {
        find(frame, |n| n.role() == Role::Grid)
            .unwrap()
            .active_descendant()
            .unwrap()
    };
    let selected = active_tile(&mut frame);

    resize(&mut frame, 160);
    assert_eq!(columns(&mut frame), 1);
    assert_eq!(jade(&mut frame).row_index(), Some(2));
    click_label(&mut frame, "Refresh");
    host.dispatch_appkit(&mut frame, None, &mut NoClipboard)
        .unwrap();
    host.dispatch_appkit(&mut frame, None, &mut NoClipboard)
        .unwrap();
    assert_eq!(jade(&mut frame).is_selected(), Some(true));
    assert_eq!(jade(&mut frame).row_index(), Some(0));
    assert_eq!(active_tile(&mut frame), selected);

    let details = |frame: &mut _| {
        find(frame, |n| {
            [n.label(), n.value()].contains(&Some("Tile identity survives refresh"))
        })
        .is_some()
    };
    click_label(&mut frame, "About");
    host.dispatch_appkit(&mut frame, None, &mut NoClipboard)
        .unwrap();
    assert!(find(&mut frame, |n| n.role() == Role::Grid).is_none());
    assert!(!details(&mut frame));
    click_label(&mut frame, "Details");
    host.dispatch_appkit(&mut frame, None, &mut NoClipboard)
        .unwrap();
    assert!(details(&mut frame));
    click_label(&mut frame, "Catalog");
    host.dispatch_appkit(&mut frame, None, &mut NoClipboard)
        .unwrap();
    assert_eq!(jade(&mut frame).is_selected(), Some(true));
    assert_eq!(active_tile(&mut frame), selected);
    assert!(!details(&mut frame));
    click_label(&mut frame, "About");
    host.dispatch_appkit(&mut frame, None, &mut NoClipboard)
        .unwrap();
    assert!(details(&mut frame));

    let selections: Vec<_> = trace
        .borrow()
        .iter()
        .filter_map(|message| match message {
            WidgetMessage::GridSelected { key, .. } => Some(*key),
            _ => None,
        })
        .collect();
    assert_eq!(selections, [RowKey(3)]);
}
