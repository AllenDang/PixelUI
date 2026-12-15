//! Browse a keyed catalog with retained tabs and a disclosure.
mod ui;

use pixelui::{
    controls::{ControlId, ControlKind, ControlSpec, RadioGroup},
    desktop::{WidgetWindow, run_interactive_windows},
    layout::{LayoutNode, LogicalSize, MeasuredLayout, StripAxis},
    scene::{NodeId, Scene},
    widgets::{GridItem, RowKey, Theme, VirtualGrid, Widget, WidgetError, WidgetMessage, Widgets},
};

const PAGES: RadioGroup = RadioGroup(1);
const CATALOG: ControlId = ControlId(1);
const ABOUT: ControlId = ControlId(2);
const DETAILS: ControlId = ControlId(3);
const REFRESH: ControlId = ControlId(4);

pub struct Catalog {
    grid: NodeId,
    status: NodeId,
    #[cfg(test)]
    about: NodeId,
    #[cfg(test)]
    details: NodeId,
    reversed: bool,
}

fn tiles(reversed: bool) -> Vec<GridItem> {
    let mut items: Vec<_> = ["Red", "Amber", "Jade"]
        .into_iter()
        .enumerate()
        .map(|(i, label)| GridItem {
            key: RowKey(i as u64 + 1),
            label: label.into(),
            swatch: None,
        })
        .collect();
    if reversed {
        items.reverse();
    }
    items
}

impl Catalog {
    pub fn event(
        &mut self,
        message: WidgetMessage,
        scene: &mut Scene,
        widgets: &mut Widgets,
    ) -> Result<(), WidgetError> {
        match message {
            WidgetMessage::Control(event) if event.control == REFRESH => {
                widgets.replace_grid_items(scene, self.grid, tiles(!self.reversed))?;
                self.reversed = !self.reversed;
                Ok(())
            }
            WidgetMessage::GridSelected { node, key } if node == self.grid => {
                widgets.set_label(scene, self.status, format!("Selected tile {}", key.0))
            }
            _ => Ok(()),
        }
    }
}

pub fn build() -> Result<(WidgetWindow, Catalog), Box<dyn std::error::Error>> {
    let theme = Theme::default();
    let mut scene = ui::empty_scene()?;
    let mut widgets = Widgets::new(theme)?;
    let catalog = ui::slot(&mut scene, None, true, false)?;
    let about = ui::slot(&mut scene, None, true, false)?;
    let mut bind = |parent, interactive, widget| {
        let node = ui::slot(&mut scene, parent, true, interactive)?;
        widgets.bind_managed(&scene, node, widget)?;
        Ok::<_, WidgetError>(node)
    };
    let control = |id, label: &str, kind| Widget::Control {
        id,
        label: label.into(),
        skin: None,
        spec: ControlSpec {
            enabled: true,
            kind,
        },
    };
    let tab = |selected| ControlKind::Tab {
        group: PAGES,
        selected,
    };
    let catalog_tab = bind(None, true, control(CATALOG, "Catalog", tab(true)))?;
    let about_tab = bind(None, true, control(ABOUT, "About", tab(false)))?;

    let refresh = bind(Some(catalog), true, ui::button(REFRESH, "Refresh"))?;
    let status = bind(
        Some(catalog),
        false,
        Widget::Label {
            text: "Pick a tile".into(),
        },
    )?;
    let grid = bind(
        Some(catalog),
        true,
        Widget::VirtualGrid(Box::new(VirtualGrid::new(
            LogicalSize {
                width: 84,
                height: 32,
            },
            4,
            tiles(false),
        )?)),
    )?;
    let disclosure = bind(
        Some(about),
        true,
        control(
            DETAILS,
            "Details",
            ControlKind::Disclosure { expanded: false },
        ),
    )?;
    let details = bind(
        Some(about),
        false,
        Widget::Label {
            text: "Tile identity survives refresh".into(),
        },
    )?;

    // These bindings own visibility for the whole lifetime of the controls.
    widgets.bind_tab_pages(&mut scene, PAGES, &[(CATALOG, catalog), (ABOUT, about)])?;
    widgets.bind_disclosure_content(&mut scene, DETAILS, details)?;

    let tabs = [ui::leaf(catalog_tab, 82, 28), ui::leaf(about_tab, 82, 28)];
    let header = [ui::leaf(refresh, 82, 28), ui::leaf(status, 100, 28)];
    let catalog_nodes = [
        LayoutNode::Row {
            children: &header,
            gap: 4,
        },
        ui::leaf(grid, 120, 80),
    ];
    let about_nodes = [ui::leaf(disclosure, 120, 28), ui::leaf(details, 120, 28)];
    let catalog_layer = [
        ui::leaf(catalog, 120, 100),
        LayoutNode::Strip {
            axis: StripAxis::Vertical,
            children: &catalog_nodes,
            gap: 4,
            stretch_child: 1,
        },
    ];
    let about_layer = [
        ui::leaf(about, 120, 100),
        LayoutNode::Column {
            children: &about_nodes,
            gap: 4,
        },
    ];
    let pages = [
        LayoutNode::Layer {
            children: &catalog_layer,
        },
        LayoutNode::Layer {
            children: &about_layer,
        },
    ];
    let workspace = [
        LayoutNode::Row {
            children: &tabs,
            gap: 4,
        },
        LayoutNode::Layer { children: &pages },
    ];
    let layout = MeasuredLayout::measure(&LayoutNode::Strip {
        axis: StripAxis::Vertical,
        children: &workspace,
        gap: 4,
        stretch_child: 1,
    })?;
    let window = ui::window("Tile catalog", theme, scene, widgets, layout);
    Ok((
        window,
        Catalog {
            grid,
            status,
            #[cfg(test)]
            about,
            #[cfg(test)]
            details,
            reversed: false,
        },
    ))
}

pub fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (window, mut catalog) = build()?;
    run_interactive_windows(vec![window], move |message, scene, widgets| {
        catalog.event(message, scene, widgets)
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pixelui::{controls::ControlAction, layout::Scale};

    #[test]
    fn catalog_checked_navigation_and_keyed_updates_remain_consistent() {
        let (window, app) = build().unwrap();
        window.validate().unwrap();
        let (mut scene, mut widgets) = (window.view.scene, window.widgets);
        for placement in window
            .view
            .layout
            .unwrap()
            .arrange(
                LogicalSize {
                    width: 300,
                    height: 200,
                },
                Scale::new(1.).unwrap(),
            )
            .unwrap()
        {
            scene.set_bounds(placement.node, placement.bounds).unwrap();
        }
        let visible =
            |scene: &mut Scene, node| scene.paint_commands().any(|fill| fill.node == node);
        let activate = |widgets: &mut Widgets, scene: &mut Scene, id| {
            widgets.perform(scene, id, ControlAction::Activate)
        };
        assert!(visible(&mut scene, app.grid));
        assert!(!visible(&mut scene, app.about));
        activate(&mut widgets, &mut scene, ABOUT).unwrap();
        assert!(!visible(&mut scene, app.details));
        activate(&mut widgets, &mut scene, DETAILS).unwrap();
        assert!(visible(&mut scene, app.details));
        activate(&mut widgets, &mut scene, CATALOG).unwrap();
        assert!(!visible(&mut scene, app.details));
        activate(&mut widgets, &mut scene, ABOUT).unwrap();
        assert!(visible(&mut scene, app.details));
        activate(&mut widgets, &mut scene, CATALOG).unwrap();
        scene.set_focus(Some(app.grid)).unwrap();
        scene.remove(app.about).unwrap();
        assert!(activate(&mut widgets, &mut scene, ABOUT).is_err());
        assert_eq!(scene.focus(), Some(app.grid));
        assert_eq!(
            widgets.state(CATALOG).unwrap().kind,
            ControlKind::Tab {
                group: PAGES,
                selected: true
            }
        );

        widgets
            .set_grid_selection(&mut scene, app.grid, Some(RowKey(3)))
            .unwrap();
        assert!(
            widgets
                .replace_grid_items(&mut scene, app.grid, tiles(true))
                .unwrap()
        );
        let mut duplicate = tiles(false);
        duplicate[1].key = duplicate[0].key;
        assert!(
            widgets
                .replace_grid_items(&mut scene, app.grid, duplicate)
                .is_err()
        );
        assert!(
            !widgets
                .replace_grid_items(&mut scene, app.grid, tiles(true))
                .unwrap()
        );
        assert_eq!(widgets.grid_selection(app.grid), Some(RowKey(3)));
    }
}
