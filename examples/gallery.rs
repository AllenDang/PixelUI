//! One native window with retained, interactive component workspaces.

#[path = "panels/desktop_calendar.rs"]
pub mod calendar;
#[path = "panels/desktop_color.rs"]
pub mod color;
#[path = "panels/desktop_commands.rs"]
pub mod commands;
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
#[path = "panels/s3_composite.rs"]
pub mod pixel_canvas;
#[path = "panels/desktop_scroll_grid.rs"]
pub mod scroll_grid;
#[path = "panels/s5_desktop.rs"]
pub mod services;
#[path = "panels/desktop_table.rs"]
pub mod table;
#[path = "panels/s4_text_widgets.rs"]
pub mod text_editing;
#[path = "panels/desktop_text_forms.rs"]
pub mod text_forms;

use panel_support::PanelNode;
use pixelui::controls::{ControlChange, ControlId, ControlKind, ControlSpec, RadioGroup};
use pixelui::desktop::{
    DesktopAccess, DesktopError, DesktopEvent, WidgetWindow, run_desktop_windows,
};
use pixelui::layout::{LayoutNode, LogicalSize, MeasuredLayout, StripAxis};
use pixelui::scene::{NodeId, RectPx, Rgba, Scene};
use pixelui::widgets::{
    GroupKind, PageAction, PageDeck, PageId, PageMode, PageSpec, ScrollArea, Theme, Widget,
    WidgetError, WidgetMessage, Widgets,
};
use std::error::Error;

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
}

impl Category {
    const ALL: [Self; 7] = [
        Self::Controls,
        Self::Text,
        Self::Data,
        Self::Navigation,
        Self::Drawing,
        Self::Desktop,
        Self::Layout,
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
        label: "CONTROLS & STATUS",
        panel: Panel::Widget(indicators::mount),
    },
    Entry {
        key: "commands",
        category: Category::Desktop,
        label: "COMMANDS & OVERLAYS",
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
        label: "COLOR & OPACITY",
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
        label: "SEARCH & PASSWORD",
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
        label: "OUTLINE & INSPECTOR",
        panel: Panel::Widget(outline::mount),
    },
    Entry {
        key: "scroll_grid",
        category: Category::Navigation,
        label: "SCROLL & LAZY TILES",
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

const EMPTY: RectPx = RectPx {
    left: 0,
    top: 0,
    right: 0,
    bottom: 0,
};
const CLEAR: Rgba = Rgba {
    red: 0,
    green: 0,
    blue: 0,
    alpha: 0,
};
const GAP: u32 = 8;
const SPACE: LayoutNode<'static> = LayoutNode::Layer { children: &[] };

fn workspace(
    entries: &[Entry],
    title: &str,
    heading: &str,
    add_layout_lab: bool,
) -> Result<(WidgetWindow, DesktopHandler), Box<dyn Error>> {
    let theme = Theme::default();
    let (mut scene, mut widgets) = panel_support::setup(theme)?;
    let heading_node = label(&mut scene, &mut widgets, None, heading, theme.pressed)?;
    let bar = group(
        &mut scene,
        &mut widgets,
        "Component categories",
        GroupKind::TabStrip,
    )?;
    let categories: Vec<_> = Category::ALL
        .into_iter()
        .filter(|&category| {
            (add_layout_lab && category == Category::Layout)
                || entries.iter().any(|entry| entry.category == category)
        })
        .collect();
    let initial = categories.first().ok_or(WidgetError::InvalidPages)?.page();
    let pages: Vec<_> = categories
        .iter()
        .map(|category| {
            let id = category.page();
            let root = group(
                &mut scene,
                &mut widgets,
                category.label(),
                GroupKind::TabPage,
            )?;
            Ok(PageSpec { id, root })
        })
        .collect::<Result<_, WidgetError>>()?;
    let mut tab_leaves = Vec::new();
    for &category in &categories {
        let node = scene.panel_node(Some(bar), EMPTY, [true, true, true], CLEAR)?;
        widgets.bind(
            &scene,
            node,
            Widget::Control {
                id: ControlId(category.page().0),
                label: category.label().into(),
                skin: None,
                spec: ControlSpec {
                    enabled: true,
                    kind: ControlKind::Tab {
                        group: RadioGroup(0),
                        selected: category.page() == initial,
                    },
                },
            },
        )?;
        // Give long tab names extra room at narrow window widths.
        let width = (category.label().len() as u32 * 9 + 16).max(66);
        tab_leaves.push(leaf(node, width, 29));
    }

    // Allocate every page root before mounting panels so floating menus and
    // dialogs are painted above the tab strip and every page.
    let mut panes = Vec::new();
    let mut lab = None;
    let mut routes: [_; Category::ALL.len()] =
        std::array::from_fn(|_| Vec::<(&str, DesktopHandler)>::new());
    for (&category, page) in categories.iter().zip(&pages) {
        if category == Category::Layout {
            let (page_lab, handler) = layout_lab::Lab::mount(&mut scene, &mut widgets, page.root)?;
            routes[category as usize].push(("layout", widget_events(handler)));
            lab = Some((page.root, page_lab));
            continue;
        }
        let mut columns = Vec::new();
        let mut seen = Vec::new();
        for entry in entries.iter().filter(|entry| entry.category == category) {
            if seen.contains(&entry.key) {
                continue;
            }
            seen.push(entry.key);
            let title = label(
                &mut scene,
                &mut widgets,
                Some(page.root),
                entry.label,
                theme.pressed,
            )?;
            let scroll = scene.panel_node(Some(page.root), EMPTY, [true, true, false], CLEAR)?;
            let clip = scene.panel_node(Some(scroll), EMPTY, [true, false, false], CLEAR)?;
            let (inner, handler) = entry.panel.mount(&mut scene, &mut widgets, clip)?;
            let size = inner.preferred();
            // Calendar cells and inspector panes need a readable minimum.
            // Everything else can reflow substantially below its ideal width.
            let minimum = match entry.key {
                "calendar" => size.width,
                "outline" => size.width.min(300),
                _ => size.width.min(224),
            };
            let area = ScrollArea::new(clip, inner).with_width_reflow(minimum);
            let area = if matches!(
                entry.key,
                "calendar"
                    | "commands"
                    | "navigation"
                    | "outline"
                    | "pixel_canvas"
                    | "scroll_grid"
                    | "table"
                    | "text_editing"
            ) {
                area.with_stretched_height()
            } else {
                area
            };
            widgets.bind(&scene, scroll, Widget::ScrollArea(Box::new(area)))?;
            // Give the pane all remaining height, not a fixed-size card.
            columns.push([
                leaf(title, size.width, 25),
                leaf(scroll, size.width, size.height),
            ]);
            routes[category as usize].push((entry.key, handler));
        }
        panes.push((page.root, columns));
    }
    let columns: Vec<Vec<_>> = panes
        .iter()
        .map(|(_, cards)| {
            cards
                .iter()
                .map(|children| LayoutNode::Strip {
                    axis: StripAxis::Vertical,
                    children,
                    stretch_child: 1,
                    gap: 3,
                })
                .collect()
        })
        .collect();
    let layers: Vec<_> = panes
        .iter()
        .zip(&columns)
        .map(|((root, _), children)| [leaf(*root, 0, 0), LayoutNode::Row { children, gap: GAP }])
        .collect();
    let bodies: Vec<_> = layers
        .iter()
        .map(|children| LayoutNode::Layer { children })
        .collect();
    let tabs = [
        leaf(bar, 0, 0),
        LayoutNode::Flow {
            children: &tab_leaves,
            column_gap: 2,
            row_gap: 2,
        },
    ];
    let layout = if let Some((root, lab)) = &lab {
        lab.with_layout(|demo| {
            let page = [leaf(*root, 0, 0), demo];
            measure_gallery(
                heading_node,
                &tabs,
                &[
                    LayoutNode::Layer { children: &bodies },
                    LayoutNode::Layer { children: &page },
                ],
            )
        })?
    } else {
        measure_gallery(heading_node, &tabs, &bodies)?
    };
    let mut deck = PageDeck::new(&mut scene, PageMode::Tabs, &pages, initial)?;
    let size = layout.preferred();
    let window = WidgetWindow {
        view: panel_support::view(
            title,
            [size.width, size.height],
            scene,
            layout,
            theme.workspace,
        ),
        widgets,
    };
    let handler: DesktopHandler = Box::new(move |event, scene, widgets, desktop| {
        if let DesktopEvent::Widget(message) = event {
            if select_category(&mut deck, scene, &pages, message)? {
                return Ok(());
            }
            for (_, handle) in &mut routes[deck.active().0 as usize] {
                handle(DesktopEvent::Widget(message), scene, widgets, desktop)?;
            }
        } else if (deck.active() == Category::Desktop.page()
            || matches!(event, DesktopEvent::DialogComplete { .. }))
            && let Some((_, services)) = routes[Category::Desktop as usize]
                .iter_mut()
                .find(|(key, _)| *key == "services")
        {
            services(event, scene, widgets, desktop)?;
        }
        Ok(())
    });
    Ok((window, handler))
}

fn measure_gallery(
    heading_node: NodeId,
    tabs: &[LayoutNode<'_>],
    bodies: &[LayoutNode<'_>],
) -> Result<MeasuredLayout, pixelui::layout::LayoutError> {
    let chrome = [
        leaf(heading_node, 0, 30),
        LayoutNode::Layer { children: tabs },
        LayoutNode::Layer { children: bodies },
    ];
    let outer = [
        SPACE,
        LayoutNode::Strip {
            axis: StripAxis::Vertical,
            children: &chrome,
            stretch_child: 2,
            gap: GAP,
        },
        SPACE,
    ];
    let row = [
        SPACE,
        LayoutNode::Strip {
            axis: StripAxis::Vertical,
            children: &outer,
            stretch_child: 1,
            gap: GAP,
        },
        SPACE,
    ];
    MeasuredLayout::measure(&LayoutNode::Strip {
        axis: StripAxis::Horizontal,
        children: &row,
        stretch_child: 1,
        gap: GAP,
    })
}

fn select_category(
    deck: &mut PageDeck,
    scene: &mut Scene,
    pages: &[PageSpec],
    message: WidgetMessage,
) -> Result<bool, WidgetError> {
    if let WidgetMessage::Control(event) = message
        && matches!(event.change, ControlChange::Selected { .. })
        && let Some(page) = pages.iter().find(|page| page.id.0 == event.control.0)
    {
        deck.apply(scene, PageAction::Select(page.id))?;
        return Ok(true);
    }
    Ok(false)
}

fn group(
    scene: &mut Scene,
    widgets: &mut Widgets,
    name: &str,
    kind: GroupKind,
) -> Result<NodeId, WidgetError> {
    let node = scene.panel_node(None, EMPTY, [true, false, false], CLEAR)?;
    widgets.bind(
        scene,
        node,
        Widget::Group {
            label: name.into(),
            kind,
        },
    )?;
    Ok(node)
}

fn label(
    scene: &mut Scene,
    widgets: &mut Widgets,
    parent: Option<NodeId>,
    text: &str,
    fill: Rgba,
) -> Result<NodeId, WidgetError> {
    let node = scene.panel_node(parent, EMPTY, [true, false, false], fill)?;
    widgets.bind(scene, node, Widget::Label { text: text.into() })?;
    Ok(node)
}

fn leaf(node: NodeId, width: u32, height: u32) -> LayoutNode<'static> {
    LayoutNode::Leaf {
        node,
        preferred: LogicalSize { width, height },
    }
}
