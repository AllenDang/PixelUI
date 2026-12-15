//! One catalog, one native event loop. Every panel uses the same public API
//! and behavior as its standalone example, opened only when requested.

#[path = "../../../examples/panels/panel_support.rs"]
pub mod panel_support;
use panel_support::PanelNode;
#[path = "../../../examples/panels/desktop_calendar.rs"]
pub mod calendar;
#[path = "../../../examples/panels/desktop_color.rs"]
pub mod color;
#[path = "../../../examples/panels/desktop_commands.rs"]
pub mod commands;
#[path = "../../../examples/panels/desktop_indicators.rs"]
pub mod indicators;
#[path = "../../../examples/panels/desktop_navigation.rs"]
pub mod navigation;
#[path = "../../../examples/panels/desktop_outline.rs"]
pub mod outline;
#[path = "../../../examples/panels/pixel_canvas.rs"]
pub mod pixel_canvas;
#[path = "../../../examples/panels/desktop_scroll_grid.rs"]
pub mod scroll_grid;
#[path = "../../../examples/panels/desktop_services.rs"]
pub mod services;
#[path = "../../../examples/panels/desktop_table.rs"]
pub mod table;
#[path = "../../../examples/panels/text_editing.rs"]
pub mod text_editing;
#[path = "../../../examples/panels/desktop_text_forms.rs"]
pub mod text_forms;

use std::error::Error;

use pixelui::controls::{ButtonStyle, ControlChange, ControlId, ControlKind, ControlSpec};
use pixelui::desktop::{
    DesktopAccess, DesktopError, DesktopEvent, WidgetWindow, run_desktop_windows,
};
use pixelui::layout::{LayoutNode, LogicalSize, MeasuredLayout, StripAxis};
use pixelui::scene::{NodeId, RectPx, Rgba, Scene};
use pixelui::widgets::{
    LabelAlign, LabelFormat, LabelLayout, LabelOverflow, Theme, Widget, WidgetError, WidgetMessage,
    Widgets,
};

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
type Factory<H> = fn() -> Result<(WidgetWindow, H), Box<dyn Error>>;

#[derive(Clone, Copy)]
enum Panel {
    Widget(Factory<WidgetHandler>),
    Desktop(Factory<DesktopHandler>),
}

impl Panel {
    fn build(self) -> Result<(WidgetWindow, DesktopHandler), Box<dyn Error>> {
        match self {
            Self::Widget(factory) => {
                let (window, mut handle) = factory()?;
                let handler: DesktopHandler = Box::new(move |event, scene, widgets, _| {
                    if let DesktopEvent::Widget(message) = event {
                        handle(message, scene, widgets)?;
                    }
                    Ok(())
                });
                Ok((window, handler))
            }
            Self::Desktop(factory) => factory(),
        }
    }
}

struct Entry {
    label: &'static str,
    panel: Panel,
}

const ENTRIES: &[Entry] = &[
    Entry {
        label: "Controls & status",
        panel: Panel::Widget(indicators::build),
    },
    Entry {
        label: "Commands & overlays",
        panel: Panel::Widget(commands::build),
    },
    Entry {
        label: "Calendar & time",
        panel: Panel::Widget(calendar::build),
    },
    Entry {
        label: "Color & opacity",
        panel: Panel::Widget(color::build),
    },
    Entry {
        label: "Text & composition",
        panel: Panel::Desktop(text_editing::build),
    },
    Entry {
        label: "Search & password",
        panel: Panel::Desktop(text_forms::build),
    },
    Entry {
        label: "Tabs & forms",
        panel: Panel::Widget(navigation::build),
    },
    Entry {
        label: "Tables",
        panel: Panel::Widget(table::build),
    },
    Entry {
        label: "Outline & inspector",
        panel: Panel::Widget(outline::build),
    },
    Entry {
        label: "Scroll & lazy tiles",
        panel: Panel::Widget(scroll_grid::build),
    },
    Entry {
        label: "Pixel canvas & image",
        panel: Panel::Widget(pixel_canvas::build),
    },
    Entry {
        label: "Clipboard & files",
        panel: Panel::Desktop(services::build),
    },
];

pub fn main() -> Result<(), Box<dyn Error>> {
    let (hub, handler) = build()?;
    run_desktop_windows(vec![hub], handler)?;
    Ok(())
}

pub fn build() -> Result<(WidgetWindow, DesktopHandler), Box<dyn Error>> {
    let (hub, status) = hub()?;
    let handler: DesktopHandler = Box::new(move |event, scene, widgets, desktop| {
        if let DesktopEvent::Widget(WidgetMessage::Control(event)) = event
            && event.change == ControlChange::Activated
            && let Some(entry) = ENTRIES.get(event.control.0 as usize)
        {
            match entry.panel.build() {
                Ok((window, handler)) => {
                    desktop.open_window(window, handler)?;
                    widgets.set_label(scene, status, format!("Opened: {}", entry.label))?;
                }
                Err(error) => {
                    eprintln!("{}: {error}", entry.label);
                    widgets.set_label(scene, status, "Panel could not open".into())?;
                }
            }
        }
        Ok(())
    });
    Ok((hub, handler))
}

fn hub() -> Result<(WidgetWindow, NodeId), Box<dyn Error>> {
    let theme = Theme::default();
    let bounds = RectPx {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let (mut scene, mut widgets) = panel_support::setup(theme)?;
    let mut add = |widget: Widget| -> Result<NodeId, WidgetError> {
        let input = matches!(widget, Widget::Control { .. });
        let node = scene.panel_node(
            None,
            bounds,
            [true, input, input],
            Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            },
        )?;
        widgets.bind(&scene, node, widget)?;
        Ok(node)
    };
    let title = add(Widget::Label {
        text: "CINDER DESK / COMPONENT GALLERY".into(),
    })?;
    let rule = add(Widget::Separator)?;
    let status = add(Widget::Label {
        text: "Choose a panel · Tab / Enter".into(),
    })?;
    let mut entries = Vec::with_capacity(ENTRIES.len());
    for (i, entry) in ENTRIES.iter().enumerate() {
        let id = ControlId(i as u32);
        let node = add(Widget::Control {
            id,
            label: entry.label.into(),
            skin: None,
            spec: ControlSpec {
                kind: ControlKind::Button(ButtonStyle::Secondary),
                enabled: true,
            },
        })?;
        entries.push(leaf(node, 188, 31));
    }
    widgets.format_label(
        &mut scene,
        title,
        LabelFormat {
            icon: None,
            layout: LabelLayout {
                align: LabelAlign::Center,
                overflow: LabelOverflow::Ellipsis,
            },
        },
    )?;
    let layout = MeasuredLayout::measure(&LayoutNode::Strip {
        axis: StripAxis::Vertical,
        stretch_child: 2,
        gap: 4,
        children: &[
            leaf(title, 396, 34),
            leaf(rule, 396, 5),
            LayoutNode::Grid {
                columns: 2,
                gap: 4,
                children: &entries,
            },
            leaf(status, 396, 29),
        ],
    })?;
    Ok((
        WidgetWindow {
            view: panel_support::view(
                "PixelUI — Gallery",
                [396, 272],
                scene,
                layout,
                theme.workspace,
            ),
            widgets,
        },
        status,
    ))
}

fn leaf(node: NodeId, width: u32, height: u32) -> LayoutNode<'static> {
    LayoutNode::Leaf {
        node,
        preferred: LogicalSize { width, height },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_catalog_entries_construct_independent_public_windows() {
        let (hub, _) = hub().unwrap();
        let mut titles = std::collections::BTreeSet::new();
        titles.insert(hub.view.options.title);
        for entry in ENTRIES {
            let (panel, _) = entry
                .panel
                .build()
                .unwrap_or_else(|err| panic!("{}: {err}", entry.label));
            assert!(
                titles.insert(panel.view.options.title),
                "duplicate title: {}",
                entry.label
            );
            assert!(
                panel.view.layout.is_some(),
                "missing layout: {}",
                entry.label
            );
        }
    }
}
