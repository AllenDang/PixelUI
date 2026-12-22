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

#[path = "gallery/nodes.rs"]
pub mod gallery_nodes;
#[path = "gallery/workspace.rs"]
pub mod workspace;

use pixelui::desktop::{
    DesktopAccess, DesktopError, DesktopEvent, WidgetWindow, run_desktop_windows,
};
use pixelui::layout::MeasuredLayout;
use pixelui::scene::{NodeId, Scene};
use pixelui::widgets::{PageId, WidgetError, WidgetMessage, Widgets};
use std::error::Error;
use workspace::workspace;

type WidgetHandler =
    Box<dyn FnMut(WidgetMessage, &mut Scene, &mut Widgets) -> Result<(), WidgetError>>;
type DesktopHandler = Box<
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
            Self::Desktop(mount) => mount(scene, widgets, Some(clip)),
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Category {
    Controls,
    Text,
    Data,
    Navigation,
    Drawing,
    Desktop,
    Layout,
    Components,
}

impl Category {
    const ALL: [Self; 8] = [
        Self::Controls,
        Self::Text,
        Self::Data,
        Self::Navigation,
        Self::Drawing,
        Self::Desktop,
        Self::Layout,
        Self::Components,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Controls => "Controls",
            Self::Text => "Text",
            Self::Data => "Data",
            Self::Navigation => "Navigation",
            Self::Drawing => "Drawing",
            Self::Desktop => "Desktop",
            Self::Layout => "Layout",
            Self::Components => "Components",
        }
    }

    fn page(self) -> PageId {
        PageId(self as u32)
    }
}

struct Entry {
    key: &'static str,
    category: Category,
    label: &'static str,
    panel: Panel,
}

const ENTRIES: &[Entry] = &[
    Entry {
        key: "indicators",
        category: Category::Controls,
        label: "CONTROLS",
        panel: Panel::Widget(indicators::mount),
    },
    Entry {
        key: "commands",
        category: Category::Desktop,
        label: "COMMANDS",
        panel: Panel::Widget(commands::mount),
    },
    Entry {
        key: "calendar",
        category: Category::Controls,
        label: "CALENDAR & TIME",
        panel: Panel::Widget(calendar::mount),
    },
    Entry {
        key: "color",
        category: Category::Drawing,
        label: "COLOR MIXER",
        panel: Panel::Widget(color::mount),
    },
    Entry {
        key: "text_editing",
        category: Category::Text,
        label: "TEXT & COMPOSITION",
        panel: Panel::Desktop(text_editing::mount),
    },
    Entry {
        key: "text_forms",
        category: Category::Text,
        label: "SEARCH & FORMS",
        panel: Panel::Desktop(text_forms::mount),
    },
    Entry {
        key: "navigation",
        category: Category::Navigation,
        label: "TABS & FORMS",
        panel: Panel::Widget(navigation::mount),
    },
    Entry {
        key: "table",
        category: Category::Data,
        label: "TABLES",
        panel: Panel::Widget(table::mount),
    },
    Entry {
        key: "outline",
        category: Category::Data,
        label: "OUTLINE",
        panel: Panel::Widget(outline::mount),
    },
    Entry {
        key: "scroll_grid",
        category: Category::Navigation,
        label: "TILES & SCROLL",
        panel: Panel::Widget(scroll_grid::mount),
    },
    Entry {
        key: "pixel_canvas",
        category: Category::Drawing,
        label: "PIXEL CANVAS & IMAGE",
        panel: Panel::Widget(pixel_canvas::mount),
    },
    Entry {
        key: "services",
        category: Category::Desktop,
        label: "CLIPBOARD & FILES",
        panel: Panel::Desktop(services::mount),
    },
    Entry {
        key: "composites",
        category: Category::Components,
        label: "RETAINED COMPOSITES",
        panel: Panel::Widget(composites::mount),
    },
];
const ADD_LAYOUT_LAB: bool = true;

pub fn main() -> Result<(), Box<dyn Error>> {
    let (window, handler) = build()?;
    run_desktop_windows(vec![window], handler)?;
    Ok(())
}

pub fn build() -> Result<(WidgetWindow, DesktopHandler), Box<dyn Error>> {
    workspace(
        ENTRIES,
        "PixelUI — Gallery",
        "CINDER DESK / COMPONENT GALLERY",
        ADD_LAYOUT_LAB,
    )
}
