//! Mount and arrange the active Gallery workspace.

use super::gallery_nodes::{CLEAR, EMPTY, label, leaf};
use super::{Category, DesktopHandler, Entry, layout_lab, panel_support, widget_events};
use panel_support::PanelNode;
use pixelui::controls::{ControlChange, ControlId, ControlKind, ControlSpec, RadioGroup};
use pixelui::desktop::{DesktopEvent, WidgetWindow};
use pixelui::layout::{LayoutNode, MeasuredLayout, SplitPosition, StripAxis};
use pixelui::scene::{NodeId, Rgba, Scene};
use pixelui::widgets::{
    GroupKind, LabelFormat, LabelLayout, LabelOverflow, PageAction, PageDeck, PageMode, PageSpec,
    ScrollArea, TextRole, Theme, Widget, WidgetError, WidgetMessage, Widgets,
};
use std::error::Error;

const GAP: u32 = 8;
const SPACE: LayoutNode<'static> = LayoutNode::Layer { children: &[] };
const SECTION_FACE: Rgba = Rgba {
    red: 59,
    green: 47,
    blue: 66,
    alpha: 255,
};

pub(super) fn workspace(
    entries: &[Entry],
    title: &str,
    heading: &str,
    add_layout_lab: bool,
) -> Result<(WidgetWindow, DesktopHandler), Box<dyn Error>> {
    let theme = Theme::default();
    let (mut scene, mut widgets) = panel_support::setup(theme)?;
    let heading_node = label(&mut scene, &mut widgets, None, heading, theme.pressed)?;
    widgets.set_text_role(&mut scene, heading_node, TextRole::Hint)?;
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
        tab_leaves.push(leaf(node, width, 27));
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
        let mut canvas_slot = None;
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
                SECTION_FACE,
            )?;
            widgets.set_text_role(&mut scene, title, TextRole::Heading)?;
            widgets.format_label(
                &mut scene,
                title,
                LabelFormat {
                    layout: LabelLayout {
                        overflow: LabelOverflow::Ellipsis,
                        ..LabelLayout::default()
                    },
                    icon: None,
                },
            )?;
            let scroll = scene.panel_node(Some(page.root), EMPTY, [true, true, false], CLEAR)?;
            let clip = scene.panel_node(Some(scroll), EMPTY, [true, false, false], CLEAR)?;
            let (inner, handler) = entry.panel.mount(&mut scene, &mut widgets, clip)?;
            let size = inner.preferred();
            let minimum = match entry.key {
                "calendar" => size.width.min(182),
                "color" => size.width.min(150),
                "outline" | "table" => size.width.min(196),
                "text_forms" => size.width.min(150),
                "indicators" | "navigation" | "scroll_grid" => size.width.min(172),
                "commands" | "services" => size.width.min(176),
                "composites" => size.width.min(320),
                _ => size.width.min(224),
            };
            let area = ScrollArea::new(clip, inner).with_width_reflow(minimum);
            let area = if matches!(
                entry.key,
                "navigation"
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
            if entry.key == "pixel_canvas" {
                canvas_slot = Some(columns.len());
            }
            // Keep tall demos scrollable without enlarging every page.
            let preferred_height = match entry.key {
                "text_forms" => size.height.min(380),
                "composites" => size.height.min(365),
                _ => size.height,
            };
            columns.push([
                leaf(title, size.width, 25),
                leaf(scroll, size.width, preferred_height),
            ]);
            routes[category as usize].push((entry.key, handler));
        }
        // A narrower palette protects usable canvas space at 426 logical px.
        // Leave room for its scroll gutter without clipping Apply or Cancel.
        // A one-panel grammar selection should still fill the whole page.
        let split = if let Some(canvas_slot) = canvas_slot.filter(|_| columns.len() == 2) {
            let gap = scene.panel_node(Some(page.root), EMPTY, [true, false, false], CLEAR)?;
            let (share, minima) = if canvas_slot == 0 {
                (7_100, [244, 158])
            } else {
                (2_900, [158, 244])
            };
            Some((SplitPosition::new(share)?, minima, gap))
        } else {
            None
        };
        panes.push((page.root, split, columns));
    }
    let columns: Vec<Vec<_>> = panes
        .iter()
        .map(|(_, _, cards)| {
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
    let split_children: Vec<_> = panes
        .iter()
        .zip(&columns)
        .map(|((_, split, _), columns)| {
            split.as_ref().map(|(_, _, gap)| {
                [
                    LayoutNode::Layer {
                        children: &columns[..1],
                    },
                    leaf(*gap, GAP, 0),
                    LayoutNode::Layer {
                        children: &columns[1..],
                    },
                ]
            })
        })
        .collect();
    let layers: Vec<_> = panes
        .iter()
        .zip(columns.iter().zip(&split_children))
        .map(|((root, split, _), (children, split_children))| {
            [
                leaf(*root, 0, 0),
                if let (Some((position, minimum, _)), Some(children)) = (split, split_children) {
                    LayoutNode::Split {
                        axis: StripAxis::Horizontal,
                        children,
                        position,
                        minimum: *minimum,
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
    // Keep the full workbench's opening size stable as individual panels change.
    let height = if add_layout_lab {
        size.height.max(475)
    } else {
        size.height
    };
    let window = WidgetWindow {
        view: panel_support::view(title, [size.width, height], scene, layout, theme.workspace),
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
            || matches!(
                event,
                DesktopEvent::DialogComplete { .. } | DesktopEvent::ScreenColorComplete { .. }
            ))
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
        leaf(heading_node, 0, 23),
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
