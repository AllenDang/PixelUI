//! Mount the Gallery's retained category and workspace tabs.

use super::catalog::{Category, Content, Pane};
use super::gallery_nodes::{CLEAR, EMPTY, label, leaf};
use super::{DesktopHandler, Panel, bitmap_studio, layout_lab, panel_support, widget_events};
use panel_support::PanelNode;
use pixelui::controls::{ControlId, ControlKind, ControlSpec, RadioGroup};
use pixelui::desktop::{DesktopEvent, WidgetWindow};
use pixelui::layout::{LayoutNode, MeasuredLayout, SplitPosition, StripAxis};
use pixelui::scene::{NodeId, Scene};
use pixelui::widgets::{
    GroupKind, LabelFormat, LabelLayout, LabelOverflow, ScrollArea, TextRole, Theme, Widget,
    WidgetError, Widgets,
};
use std::error::Error;

const GAP: u32 = 8;
const NAV_GAP: u32 = 3;
const WORKSPACE_TAB_HEIGHT: u32 = 25;
const SPACE: LayoutNode<'static> = LayoutNode::Layer { children: &[] };
const SECTION_FACE: pixelui::scene::Rgba = Theme::OAT;
pub const STUDIO_WINDOW_SIZE: [u32; 2] = [
    bitmap_studio::STUDIO_SIZE[0] + 2 * GAP,
    bitmap_studio::STUDIO_SIZE[1] + 75,
];

pub(super) fn workspace(
    categories: &[Category],
) -> Result<(WidgetWindow, DesktopHandler), Box<dyn Error>> {
    let theme = Theme::default();
    let (mut scene, mut widgets) = panel_support::setup(theme)?;
    let desktop_face = bitmap_studio::desktop_surface(&mut scene, &mut widgets)?;
    let heading = label(
        &mut scene,
        &mut widgets,
        None,
        "PIXELUI / COMPONENT GALLERY",
        Theme::MIST,
    )?;
    widgets.set_text_role(&mut scene, heading, TextRole::Heading)?;

    let mut category_bar = TabStrip::new(
        &mut scene,
        &mut widgets,
        None,
        "Component categories",
        RadioGroup(0),
    )?;
    let mut secondary = Vec::new();
    let mut pages = Vec::new();
    // Reserve low control IDs for Gallery navigation, below the specimens' IDs.
    let mut next_id = (0..).map(ControlId);
    // Allocate navigation and page roots first so specimen overlays paint above them.
    for category in categories {
        let root = group(
            &mut scene,
            &mut widgets,
            None,
            category.name,
            GroupKind::TabPage,
        )?;
        let category_tab = next_id.next().unwrap();
        category_bar.add(
            &mut scene,
            &mut widgets,
            category_tab,
            root,
            category.name,
            false,
        )?;
    }
    for (category, &(category_tab, root)) in categories.iter().zip(&category_bar.pages) {
        if let [only] = category.workspaces {
            if matches!(only.content, Content::BitmapStudio) {
                secondary.push(Secondary::None);
                pages.push((category_tab, None, root, &only.content));
                continue;
            }
            let hint = label(
                &mut scene,
                &mut widgets,
                Some(root),
                only.name,
                SECTION_FACE,
            )?;
            widgets.set_text_role(&mut scene, hint, TextRole::Hint)?;
            secondary.push(Secondary::Hint(hint));
            pages.push((category_tab, None, root, &only.content));
        } else {
            let mut tabs = TabStrip::new(
                &mut scene,
                &mut widgets,
                Some(root),
                "Workspaces",
                RadioGroup(category_tab.0 + 1),
            )?;
            for demo in category.workspaces {
                let page = group(
                    &mut scene,
                    &mut widgets,
                    Some(root),
                    demo.name,
                    GroupKind::TabPage,
                )?;
                let id = next_id.next().unwrap();
                tabs.add(&mut scene, &mut widgets, id, page, demo.name, true)?;
                pages.push((category_tab, Some(id), page, &demo.content));
            }
            secondary.push(Secondary::Tabs(tabs));
        }
    }

    let mut routes = Vec::new();
    let mut panes = Vec::new();
    let mut lab = None;
    let mut studio_view = SPACE;
    for (category, tab, root, content) in pages {
        let mut route = Route {
            category,
            tab,
            widgets: Vec::new(),
            services: None,
        };
        let (specs, canvas) = match content {
            Content::Panes(panes) => (*panes, false),
            Content::Canvas(panes) => (panes.as_slice(), true),
            Content::BitmapStudio => {
                let scroll = scene.panel_node(Some(root), EMPTY, [true, true, false], CLEAR)?;
                let clip = scene.panel_node(Some(scroll), EMPTY, [true, false, false], CLEAR)?;
                let (inner, handle) = bitmap_studio::mount(&mut scene, &mut widgets, clip)?;
                let preferred = inner.preferred();
                let area = ScrollArea::new(clip, inner)
                    .with_width_reflow(preferred.width)
                    .with_stretched_height();
                widgets.bind(&scene, scroll, Widget::ScrollArea(Box::new(area)))?;
                studio_view = leaf(scroll, 0, 0);
                route.widgets.push(widget_events(handle));
                routes.push(route);
                continue;
            }
            Content::LayoutLab => {
                let (page_lab, handler) = layout_lab::Lab::mount(&mut scene, &mut widgets, root)?;
                lab = Some((root, page_lab));
                route.widgets.push(widget_events(handler));
                routes.push(route);
                continue;
            }
        };
        let mut cards = Vec::new();
        for spec in specs {
            let (card, handler) = mount_pane(&mut scene, &mut widgets, root, spec)?;
            cards.push(card);
            if matches!(spec.panel, Panel::Services(_)) {
                route.services = Some(handler);
            } else {
                route.widgets.push(handler);
            }
        }
        let divider = canvas
            .then(|| scene.panel_node(Some(root), EMPTY, [true, false, false], CLEAR))
            .transpose()?;
        panes.push((tab.map(|_| root), cards, divider));
        routes.push(route);
    }

    let columns: Vec<Vec<_>> = panes
        .iter()
        .map(|(_, cards, _)| {
            cards
                .iter()
                .map(|children| LayoutNode::Strip {
                    axis: StripAxis::Vertical,
                    children,
                    stretch_child: 1,
                    gap: NAV_GAP,
                })
                .collect()
        })
        .collect();
    let splits: Vec<_> = panes
        .iter()
        .zip(&columns)
        .map(|((_, _, divider), children)| {
            divider.map(|gap| {
                [
                    LayoutNode::Layer {
                        children: &children[..1],
                    },
                    leaf(gap, GAP, 0),
                    LayoutNode::Layer {
                        children: &children[1..],
                    },
                ]
            })
        })
        .collect();
    let canvas_share = SplitPosition::new(7_100)?;
    let layers: Vec<_> = panes
        .iter()
        .zip(columns.iter().zip(&splits))
        .map(|((root, _, _), (children, split))| {
            [
                root.map_or(SPACE, |node| leaf(node, 0, 0)),
                if let Some(children) = split {
                    LayoutNode::Split {
                        axis: StripAxis::Horizontal,
                        children,
                        position: &canvas_share,
                        minimum: [244, 158],
                    }
                } else {
                    LayoutNode::Row { children, gap: GAP }
                },
            ]
        })
        .collect();
    let bodies: Vec<_> = layers
        .iter()
        .map(|children| LayoutNode::Layer { children })
        .collect();
    let roots: Vec<_> = category_bar
        .pages
        .iter()
        .map(|&(_, root)| leaf(root, 0, 0))
        .collect();
    let secondary_layers: Vec<_> = secondary.iter().map(Secondary::layers).collect();
    let browse: Vec<_> = secondary_layers
        .iter()
        .map(|children| LayoutNode::Layer { children })
        .collect();
    let layout = if let Some((root, lab)) = &lab {
        lab.with_layout(|demo| {
            let page = [leaf(*root, 0, 0), demo];
            let layers = [
                LayoutNode::Layer { children: &bodies },
                LayoutNode::Layer { children: &page },
            ];
            measure_gallery(
                [heading, desktop_face],
                &category_bar.layers(),
                &roots,
                &browse,
                &layers,
                studio_view,
            )
        })?
    } else {
        measure_gallery(
            [heading, desktop_face],
            &category_bar.layers(),
            &roots,
            &browse,
            &bodies,
            studio_view,
        )?
    };
    category_bar.bind(&mut scene, &mut widgets)?;
    for bar in secondary {
        if let Secondary::Tabs(bar) = bar {
            bar.bind(&mut scene, &mut widgets)?;
        }
    }

    let size = layout.preferred();
    let window = WidgetWindow {
        view: panel_support::view(
            "PixelUI — Gallery",
            [
                size.width.max(STUDIO_WINDOW_SIZE[0]),
                size.height.max(STUDIO_WINDOW_SIZE[1]),
            ],
            scene,
            layout,
            theme.workspace,
        ),
        widgets,
    };
    let handler: DesktopHandler = Box::new(move |event, scene, widgets, desktop| {
        if let DesktopEvent::Widget(message) = event {
            if let Some(route) = routes.iter_mut().find(|route| route.active(widgets)) {
                for handle in route.widgets.iter_mut().chain(&mut route.services) {
                    handle(DesktopEvent::Widget(message), scene, widgets, desktop)?;
                }
            }
        } else {
            // Complete native requests even after the user leaves Desktop.
            // An unsolicited file drop, on the other hand, belongs only to the active workspace.
            let completion = matches!(
                event,
                DesktopEvent::DialogComplete { .. } | DesktopEvent::ScreenColorComplete { .. }
            );
            if let Some(route) = routes
                .iter_mut()
                .find(|route| route.services.is_some() && (completion || route.active(widgets)))
                && let Some(handle) = &mut route.services
            {
                handle(event, scene, widgets, desktop)?;
            }
        }
        Ok(())
    });
    Ok((window, handler))
}

struct Route {
    category: ControlId,
    tab: Option<ControlId>,
    widgets: Vec<DesktopHandler>,
    services: Option<DesktopHandler>,
}

impl Route {
    fn active(&self, widgets: &Widgets) -> bool {
        let selected = |id| {
            widgets
                .state(id)
                .is_some_and(|spec| matches!(spec.kind, ControlKind::Tab { selected: true, .. }))
        };
        selected(self.category) && self.tab.is_none_or(selected)
    }
}

fn mount_pane(
    scene: &mut Scene,
    widgets: &mut Widgets,
    root: NodeId,
    pane: &Pane,
) -> Result<([LayoutNode<'static>; 2], DesktopHandler), Box<dyn Error>> {
    let title = label(scene, widgets, Some(root), pane.title, SECTION_FACE)?;
    widgets.set_text_role(scene, title, TextRole::Heading)?;
    widgets.format_label(
        scene,
        title,
        LabelFormat {
            layout: LabelLayout {
                overflow: LabelOverflow::Ellipsis,
                ..LabelLayout::default()
            },
            icon: None,
        },
    )?;
    let scroll = scene.panel_node(Some(root), EMPTY, [true, true, false], CLEAR)?;
    let clip = scene.panel_node(Some(scroll), EMPTY, [true, false, false], CLEAR)?;
    let (inner, handler) = pane.panel.mount(scene, widgets, clip)?;
    let size = inner.preferred();
    let area = ScrollArea::new(clip, inner).with_width_reflow(pane.minimum_width.min(size.width));
    let area = if pane.stretch_height {
        area.with_stretched_height()
    } else {
        area
    };
    widgets.bind(scene, scroll, Widget::ScrollArea(Box::new(area)))?;
    Ok((
        [
            leaf(title, size.width, 25),
            leaf(scroll, size.width, size.height.min(pane.height_limit)),
        ],
        handler,
    ))
}

struct TabStrip {
    root: NodeId,
    group: RadioGroup,
    tabs: Vec<LayoutNode<'static>>,
    pages: Vec<(ControlId, NodeId)>,
}

impl TabStrip {
    fn new(
        scene: &mut Scene,
        widgets: &mut Widgets,
        parent: Option<NodeId>,
        name: &str,
        id: RadioGroup,
    ) -> Result<Self, WidgetError> {
        Ok(Self {
            root: group(scene, widgets, parent, name, GroupKind::TabStrip)?,
            group: id,
            tabs: Vec::new(),
            pages: Vec::new(),
        })
    }

    fn add(
        &mut self,
        scene: &mut Scene,
        widgets: &mut Widgets,
        id: ControlId,
        page: NodeId,
        name: &str,
        compact: bool,
    ) -> Result<(), WidgetError> {
        let node = scene.panel_node(Some(self.root), EMPTY, [true, true, true], CLEAR)?;
        widgets.bind(
            scene,
            node,
            Widget::Control {
                id,
                label: name.into(),
                skin: None,
                spec: ControlSpec {
                    enabled: true,
                    kind: ControlKind::Tab {
                        group: self.group,
                        selected: self.pages.is_empty(),
                    },
                },
            },
        )?;
        let width = if compact {
            widgets.set_text_role(scene, node, TextRole::Hint)?;
            // The Aseprite strike uses whole 2px dots at 1× display density.
            (name.len() as u32 * 10 + 20).max(64)
        } else {
            (name.len() as u32 * 9 + 20).max(66)
        };
        self.tabs.push(leaf(
            node,
            width,
            if compact { WORKSPACE_TAB_HEIGHT } else { 28 },
        ));
        self.pages.push((id, page));
        Ok(())
    }

    fn bind(self, scene: &mut Scene, widgets: &mut Widgets) -> Result<(), WidgetError> {
        widgets.bind_tab_pages(scene, self.group, &self.pages)
    }

    fn layers(&self) -> [LayoutNode<'_>; 2] {
        [
            leaf(self.root, 0, 0),
            LayoutNode::Flow {
                children: &self.tabs,
                column_gap: NAV_GAP,
                row_gap: NAV_GAP,
            },
        ]
    }
}

enum Secondary {
    Tabs(TabStrip),
    Hint(NodeId),
    None,
}

impl Secondary {
    fn layers(&self) -> [LayoutNode<'_>; 2] {
        match self {
            Self::Tabs(tabs) => tabs.layers(),
            Self::Hint(node) => [leaf(*node, 0, WORKSPACE_TAB_HEIGHT), SPACE],
            Self::None => [SPACE, SPACE],
        }
    }
}

fn measure_gallery(
    [heading, desktop_face]: [NodeId; 2],
    tabs: &[LayoutNode<'_>],
    roots: &[LayoutNode<'_>],
    browse: &[LayoutNode<'_>],
    bodies: &[LayoutNode<'_>],
    studio_view: LayoutNode<'_>,
) -> Result<MeasuredLayout, pixelui::layout::LayoutError> {
    let content = [
        LayoutNode::Layer { children: browse },
        LayoutNode::Layer { children: bodies },
    ];
    let categories = [
        LayoutNode::Layer { children: roots },
        LayoutNode::Strip {
            axis: StripAxis::Vertical,
            children: &content,
            stretch_child: 1,
            gap: GAP,
        },
        studio_view,
    ];
    let chrome = [
        leaf(heading, 0, 23),
        LayoutNode::Layer { children: tabs },
        LayoutNode::Layer {
            children: &categories,
        },
    ];
    let outer = [
        SPACE,
        LayoutNode::Strip {
            axis: StripAxis::Vertical,
            children: &chrome,
            stretch_child: 2,
            gap: NAV_GAP,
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
    MeasuredLayout::measure(&LayoutNode::Layer {
        children: &[
            leaf(desktop_face, 0, 0),
            LayoutNode::Strip {
                axis: StripAxis::Horizontal,
                stretch_child: 1,
                gap: GAP,
                children: &row,
            },
        ],
    })
}

fn group(
    scene: &mut Scene,
    widgets: &mut Widgets,
    parent: Option<NodeId>,
    name: &str,
    kind: GroupKind,
) -> Result<NodeId, WidgetError> {
    let node = scene.panel_node(parent, EMPTY, [true, false, false], CLEAR)?;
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
