//! Retained navigation, feedback and disclosure controls.

#[path = "panels/composites.rs"]
mod composites;
#[path = "panels/panel_support.rs"]
mod panel_support;

use pixelui::{
    desktop::{WidgetWindow, run_interactive_windows},
    widgets::Theme,
};
use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    let theme = Theme::default();
    let (mut scene, mut widgets) = panel_support::setup(theme)?;
    let (layout, handler) = composites::mount(&mut scene, &mut widgets, None)?;
    let size = layout.preferred();
    let window = WidgetWindow {
        view: panel_support::view(
            "PixelUI composites",
            [size.width, size.height],
            scene,
            layout,
            theme.workspace,
        ),
        widgets,
    };
    run_interactive_windows(vec![window], handler)?;
    Ok(())
}

#[test]
fn standalone_components_build_and_toggle_inspector() {
    use pixelui::{
        controls::ControlAction,
        widgets::{Widget, WidgetMessage},
    };

    let (mut scene, mut widgets) = panel_support::setup(Theme::default()).unwrap();
    let (_, mut handler) = composites::mount(&mut scene, &mut widgets, None).unwrap();
    let event = widgets
        .perform(&mut scene, composites::SHOW, ControlAction::Activate)
        .unwrap();
    handler(WidgetMessage::Control(event), &mut scene, &mut widgets).unwrap();
    assert!(
        matches!(widgets.widget(&scene, event.node), Some(Widget::Control { label, .. }) if label == "Show inspector")
    );
    let event = widgets
        .perform(&mut scene, composites::NOTIFY, ControlAction::Activate)
        .unwrap();
    handler(WidgetMessage::Control(event), &mut scene, &mut widgets).unwrap();
}
