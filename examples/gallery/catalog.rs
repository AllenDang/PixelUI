//! Gallery information architecture: categories, workspaces, and their specimens.

use super::{
    Panel, calendar, color, commands, composites, indicators, navigation, outline, pixel_canvas,
    scroll_grid, services, table, text_editing, text_forms,
};

pub(super) struct Category {
    pub name: &'static str,
    pub workspaces: &'static [Workspace],
}

pub(super) struct Workspace {
    // With one workspace, this appears as a subtitle rather than a redundant tab.
    pub name: &'static str,
    pub content: Content,
}

pub(super) enum Content {
    Panes(&'static [Pane]),
    // The canvas gets most of the width; the color tools stay beside it.
    Canvas(&'static [Pane; 2]),
    LayoutLab,
    BitmapStudio,
}

#[derive(Clone, Copy)]
pub(super) struct Pane {
    pub title: &'static str,
    pub panel: Panel,
    pub minimum_width: u32,
    pub stretch_height: bool,
    pub height_limit: u32,
}

impl Pane {
    const fn new(title: &'static str, panel: Panel, minimum_width: u32) -> Self {
        Self {
            title,
            panel,
            minimum_width,
            stretch_height: false,
            height_limit: u32::MAX,
        }
    }

    const fn stretch(mut self) -> Self {
        self.stretch_height = true;
        self
    }

    const fn limit_height(mut self, limit: u32) -> Self {
        self.height_limit = limit;
        self
    }
}

pub(super) const CATEGORIES: &[Category] = &[
    Category {
        name: "Studio",
        workspaces: &[Workspace {
            name: "Bitmap Studio",
            content: Content::BitmapStudio,
        }],
    },
    Category {
        name: "Inputs",
        workspaces: &[
            Workspace {
                name: "Controls",
                content: Content::Panes(&[
                    Pane::new("Values & Status", Panel::Widget(indicators::mount), 172),
                    Pane::new("Date & Time Pickers", Panel::Widget(calendar::mount), 182),
                ]),
            },
            Workspace {
                name: "Text & Forms",
                content: Content::Panes(&[
                    Pane::new(
                        "Text Editing & IME",
                        Panel::Desktop(text_editing::mount),
                        224,
                    )
                    .stretch(),
                    Pane::new("Search & Forms", Panel::Desktop(text_forms::mount), 150)
                        .limit_height(380),
                ]),
            },
        ],
    },
    Category {
        name: "Data",
        workspaces: &[
            Workspace {
                name: "Tables & Trees",
                content: Content::Panes(&[
                    Pane::new("Data Table", Panel::Widget(table::mount), 196).stretch(),
                    Pane::new("Tree & Inspector", Panel::Widget(outline::mount), 196).stretch(),
                ]),
            },
            Workspace {
                name: "Tiles & Scroll",
                content: Content::Panes(&[Pane::new(
                    "Tile Grid & 2D Scroll",
                    Panel::Widget(scroll_grid::mount),
                    172,
                )
                .stretch()]),
            },
        ],
    },
    Category {
        name: "Interface",
        workspaces: &[
            Workspace {
                name: "Tabs & Pages",
                content: Content::Panes(&[Pane::new(
                    "Tabs, Page Stack & Disclosure",
                    Panel::Widget(navigation::mount),
                    172,
                )
                .stretch()]),
            },
            Workspace {
                name: "Menus",
                content: Content::Panes(&[Pane::new(
                    "Menus & Commands",
                    Panel::Widget(commands::mount),
                    176,
                )]),
            },
            Workspace {
                name: "Layout",
                content: Content::LayoutLab,
            },
            Workspace {
                name: "Patterns",
                content: Content::Panes(&[Pane::new(
                    "Asset Workspace",
                    Panel::Widget(composites::mount),
                    320,
                )
                .limit_height(365)]),
            },
        ],
    },
    Category {
        name: "Canvas",
        workspaces: &[Workspace {
            name: "Pixel editing and color tools",
            content: Content::Canvas(&[
                Pane::new(
                    "Pixel Canvas & Image",
                    Panel::Widget(pixel_canvas::mount),
                    224,
                )
                .stretch(),
                Pane::new("Color Mixer", Panel::Widget(color::mount), 150),
            ]),
        }],
    },
    Category {
        name: "Desktop",
        workspaces: &[Workspace {
            name: "Native system integration",
            content: Content::Panes(&[Pane::new(
                "Clipboard, Files & Screen Color",
                Panel::Services(services::mount),
                176,
            )]),
        }],
    },
];
