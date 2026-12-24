//! One native window with retained, interactive component workspaces.

#[path = "panels/desktop_calendar.rs"]
pub mod calendar;
#[path = "panels/desktop_color.rs"]
pub mod color;
#[path = "panels/desktop_commands.rs"]
pub mod commands;
#[path = "panels/composites.rs"]
mod composites;
#[path = "panels/desktop_indicators.rs"]
pub mod indicators;
#[path = "panels/layout_lab.rs"]
pub mod layout_lab;
#[path = "panels/desktop_navigation.rs"]
pub mod navigation;
#[path = "panels/desktop_outline.rs"]
pub mod outline;
#[path = "panels/panel_support.rs"]
pub mod panel_support;
#[path = "panels/pixel_canvas.rs"]
pub mod pixel_canvas;
#[path = "panels/desktop_scroll_grid.rs"]
pub mod scroll_grid;
#[path = "panels/desktop_services.rs"]
pub mod services;
#[path = "panels/desktop_table.rs"]
pub mod table;
#[path = "panels/text_editing.rs"]
pub mod text_editing;
#[path = "panels/desktop_text_forms.rs"]
pub mod text_forms;

#[path = "gallery/bitmap_studio.rs"]
pub mod bitmap_studio;
#[path = "gallery/catalog.rs"]
mod catalog;
#[path = "gallery/nodes.rs"]
pub mod gallery_nodes;
#[path = "gallery/workspace.rs"]
pub mod workspace;

use pixelui::desktop::{
    DesktopAccess, DesktopError, DesktopEvent, WidgetWindow, run_desktop_windows,
};
use pixelui::layout::MeasuredLayout;
use pixelui::scene::{NodeId, Scene};
use pixelui::widgets::{WidgetError, WidgetMessage, Widgets};
use std::error::Error;
use workspace::workspace;

type WidgetHandler =
    Box<dyn FnMut(WidgetMessage, &mut Scene, &mut Widgets) -> Result<(), WidgetError>>;
pub(crate) type DesktopHandler = Box<
    dyn FnMut(
        DesktopEvent,
        &mut Scene,
        &mut Widgets,
        &mut DesktopAccess<'_>,
    ) -> Result<(), DesktopError>,
>;
type Mount<H> =
    fn(&mut Scene, &mut Widgets, Option<NodeId>) -> Result<(MeasuredLayout, H), Box<dyn Error>>;

#[derive(Clone, Copy)]
enum Panel {
    Widget(Mount<WidgetHandler>),
    Desktop(Mount<DesktopHandler>),
    Services(Mount<DesktopHandler>),
}

impl Panel {
    fn mount(
        self,
        scene: &mut Scene,
        widgets: &mut Widgets,
        clip: NodeId,
    ) -> Result<(MeasuredLayout, DesktopHandler), Box<dyn Error>> {
        match self {
            Self::Widget(mount) => {
                let (layout, handle) = mount(scene, widgets, Some(clip))?;
                Ok((layout, widget_events(handle)))
            }
            Self::Desktop(mount) | Self::Services(mount) => mount(scene, widgets, Some(clip)),
        }
    }
}

fn widget_events(mut handle: WidgetHandler) -> DesktopHandler {
    Box::new(move |event, scene, widgets, _| {
        if let DesktopEvent::Widget(message) = event {
            handle(message, scene, widgets)?;
        }
        Ok(())
    })
}

pub fn main() -> Result<(), Box<dyn Error>> {
    let (window, handler) = build()?;
    run_desktop_windows(vec![window], handler)?;
    Ok(())
}

pub fn build() -> Result<(WidgetWindow, DesktopHandler), Box<dyn Error>> {
    workspace(catalog::CATEGORIES)
}
