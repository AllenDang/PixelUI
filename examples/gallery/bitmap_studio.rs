//! A pixel editing studio built around the classic Macintosh workspace.
//! The UI is drawn live; no reference screenshots or original Adobe assets ship.

#[path = "bitmap_studio/chrome.rs"]
mod chrome;
#[path = "bitmap_studio/document.rs"]
mod document;
#[path = "bitmap_studio/studio.rs"]
mod studio;

use chrome::{Button, Chrome};
use document::{Document, Tool};
use pixelui::{
    controls::{ButtonStyle, ControlChange, ControlId, ControlKind, ControlSpec},
    layout::{LayoutNode, LogicalSize, MeasuredLayout, StripAxis},
    scene::{NodeId, Scene},
    widgets::{
        CustomWidget, DialogOutcome, Icon, IconStyle, LabelAlign, LabelFormat, LabelLayout,
        OverlayKind, OverlayPlacement, Widget, WidgetError, WidgetMessage, Widgets,
    },
};
use std::{collections::BTreeMap, error::Error};

use super::{WidgetHandler, panel_support::PanelNode};

const EMPTY: pixelui::scene::RectPx = pixelui::scene::RectPx {
    left: 0,
    top: 0,
    right: 0,
    bottom: 0,
};
const CLEAR: pixelui::scene::Rgba = pixelui::scene::Rgba {
    alpha: 0,
    ..chrome::BLACK
};
const SPACE: LayoutNode<'static> = LayoutNode::Layer { children: &[] };
pub const STUDIO_SIZE: [u32; 2] = [ui(760), ui(424)];
const CONTROL_BASE: u32 = 50_000;

const fn control_id(code: u32) -> ControlId {
    ControlId(CONTROL_BASE + code)
}
const NEW: u32 = 1;
const CLOSE: u32 = 2;
const REVERT: u32 = 3;
const UNDO: u32 = 4;
const CLEAR_IMAGE: u32 = 5;
const FILL: u32 = 6;
const INVERT: u32 = 7;
const FLIP_H: u32 = 8;
const FLIP_V: u32 = 9;
const ZOOM_IN: u32 = 10;
const ZOOM_OUT: u32 = 11;
const PALETTE: u32 = 12;
const ACTUAL_SIZE: u32 = 13;
const ABOUT: u32 = 14;
const OK: u32 = 15;
const PAN_LEFT: u32 = 16;
const PAN_RIGHT: u32 = 17;
const PAN_UP: u32 = 18;
const PAN_DOWN: u32 = 19;
const TOOL_BASE: u32 = 100;
const HAND: usize = 4;

const TOOLS: [(&str, Option<Tool>); 20] = [
    ("Rectangular marquee", None),
    ("Elliptical marquee", None),
    ("Lasso", None),
    ("Magic wand", None),
    ("Hand", Some(Tool::Hand)),
    ("Zoom", Some(Tool::Zoom)),
    ("Crop", None),
    ("Type", None),
    ("Paint bucket", None),
    ("Gradient", None),
    ("Line", None),
    ("Eyedropper", Some(Tool::Eyedropper)),
    ("Eraser", Some(Tool::Eraser)),
    ("Pencil", Some(Tool::Pencil)),
    ("Airbrush", None),
    ("Paintbrush", Some(Tool::Brush)),
    ("Rubber stamp", None),
    ("Smudge", None),
    ("Blur", None),
    ("Sharpen", None),
];

pub(super) fn desktop_surface(
    scene: &mut Scene,
    widgets: &mut Widgets,
) -> Result<NodeId, WidgetError> {
    let node = scene.panel_node(None, EMPTY, [true, false, false], CLEAR)?;
    widgets.bind_custom(scene, node, Chrome::Desktop)?;
    Ok(node)
}

pub(super) fn mount(
    scene: &mut Scene,
    widgets: &mut Widgets,
    root: NodeId,
) -> Result<(MeasuredLayout, WidgetHandler), Box<dyn Error>> {
    let mut b = Builder {
        scene,
        widgets,
        root,
        next: 1_000,
        command_menus: BTreeMap::new(),
    };
    // Insert from back to front. Modal overlays stay at window level.
    // The scroll pane paints an opaque body; give Studio its own stippled desk.
    let desktop = b.custom(None, Chrome::Desktop, false)?;
    let (menu_chrome, headings) = b.menu_bar()?;
    let palette = b.custom(None, Chrome::Tray(chrome::SAGE), false)?;
    let grip = b.custom(Some(palette), Chrome::Grip, false)?;
    let tool_heading = b.label(Some(palette), "TOOLS")?;
    let mut tools = Vec::new();
    for (i, (name, tool)) in TOOLS.into_iter().enumerate() {
        tools.push(b.custom(
            Some(palette),
            Button::new(
                name,
                chrome::TOOLS[i],
                tool.map(|_| TOOL_BASE + i as u32),
                i == HAND,
            ),
            tool.is_some(),
        )?);
    }
    let grid_edge = b.custom(Some(palette), Chrome::GridEdge, false)?;
    let swatch = b.custom(Some(palette), Chrome::Swatch(true), false)?;
    let ink_heading = b.label(Some(palette), "INK")?;
    let model = Document::default();
    let mut studio = studio::Studio::mount(&mut b, &model)?;

    let doc = b.custom(None, Chrome::Frame, false)?;
    let title_bar = b.custom(Some(doc), Chrome::Title, false)?;
    let title = b.label(Some(doc), "Lantern (1:1)")?;
    let close = b.custom(
        Some(doc),
        Button::new("Close document", chrome::CLOSE, Some(CLOSE), false),
        true,
    )?;
    let zoom_box = b.custom(
        Some(doc),
        Button::new("Actual size", chrome::ZOOM_BOX, Some(ACTUAL_SIZE), false),
        true,
    )?;
    let canvas = b.custom(Some(doc), model, true)?;
    let up = b.custom(
        Some(doc),
        Button::new("Scroll up", chrome::UP, Some(PAN_UP), false),
        true,
    )?;
    let down = b.custom(
        Some(doc),
        Button::new("Scroll down", chrome::DOWN, Some(PAN_DOWN), false),
        true,
    )?;
    let left = b.custom(
        Some(doc),
        Button::new("Scroll left", chrome::LEFT, Some(PAN_LEFT), false),
        true,
    )?;
    let right = b.custom(
        Some(doc),
        Button::new("Scroll right", chrome::RIGHT, Some(PAN_RIGHT), false),
        true,
    )?;
    let vertical = b.custom(
        Some(doc),
        Chrome::Track {
            vertical: true,
            position: 50,
        },
        false,
    )?;
    let horizontal = b.custom(
        Some(doc),
        Chrome::Track {
            vertical: false,
            position: 50,
        },
        false,
    )?;
    let status = b.label(Some(doc), "1-bit")?;
    let grow = b.custom(Some(doc), Chrome::Symbol(chrome::GROW), false)?;

    let palette_toggle = b.menus(&headings)?;
    let about = b.overlay(OverlayKind::Dialog)?;
    let about_text = b.label(Some(about), "PixelUI · Macintosh Workspace")?;
    let ok = b.button(Some(about), "OK", Some(OK))?;
    b.widgets.layout_overlay(
        b.scene,
        about,
        OverlayPlacement::Center,
        MeasuredLayout::measure(&LayoutNode::Column {
            children: &[leaf(about_text, 240, 44), leaf(ok, 240, 22)],
            gap: 4,
        })?,
    )?;
    let discard = studio::Discard::mount(&mut b)?;
    studio.sync(b.scene, b.widgets, canvas, true)?;

    let head = [
        leaf(menu_chrome, 0, 20),
        LayoutNode::Strip {
            axis: StripAxis::Vertical,
            stretch_child: 1,
            gap: 0,
            children: &[
                LayoutNode::Strip {
                    axis: StripAxis::Horizontal,
                    stretch_child: headings.len(),
                    gap: 0,
                    children: &[
                        leaf(headings[0], 33, 19),
                        leaf(headings[1], 37, 19),
                        leaf(headings[2], 38, 19),
                        leaf(headings[3], 49, 19),
                        leaf(headings[4], 55, 19),
                        leaf(headings[5], 54, 19),
                        leaf(headings[6], 62, 19),
                        SPACE,
                    ],
                },
                SPACE,
            ],
        },
    ];
    let tool_cells = tools
        .iter()
        .map(|&node| leaf(node, 25, 22))
        .collect::<Vec<_>>();
    let palette_rows = [
        leaf(grip, 50, 8),
        leaf(tool_heading, 50, 17),
        LayoutNode::Layer {
            children: &[
                LayoutNode::Grid {
                    children: &tool_cells,
                    columns: 2,
                    gap: 0,
                },
                leaf(grid_edge, 0, 0),
            ],
        },
        leaf(swatch, 50, 43),
        leaf(ink_heading, 50, 15),
    ];
    let palette_content = LayoutNode::Column {
        children: &palette_rows,
        gap: 1,
    };
    let palette_width = 56;
    let title_contents = [
        leaf(title_bar, 0, 16),
        leaf(title, 134, 16),
        LayoutNode::Strip {
            axis: StripAxis::Horizontal,
            stretch_child: 1,
            gap: 0,
            children: &[leaf(close, 15, 16), SPACE, leaf(zoom_box, 15, 16)],
        },
    ];
    let vertical_strip = [leaf(up, 15, 15), leaf(vertical, 15, 0), leaf(down, 15, 15)];
    let doc_body = [
        leaf(canvas, 260, 100),
        LayoutNode::Strip {
            axis: StripAxis::Vertical,
            stretch_child: 1,
            gap: 0,
            children: &vertical_strip,
        },
    ];
    let status_bar = [
        leaf(status, 64, 15),
        leaf(left, 15, 15),
        leaf(horizontal, 0, 15),
        leaf(right, 15, 15),
        leaf(grow, 15, 15),
    ];
    let doc_rows = [
        LayoutNode::Layer {
            children: &title_contents,
        },
        LayoutNode::Strip {
            axis: StripAxis::Horizontal,
            stretch_child: 0,
            gap: 0,
            children: &doc_body,
        },
        LayoutNode::Strip {
            axis: StripAxis::Horizontal,
            stretch_child: 2,
            gap: 0,
            children: &status_bar,
        },
    ];
    let layout = studio.with_layout(|toolbar, inspector, footer| {
        inset(3, 3, palette_content, |palette_content| {
            let palette_area = [
                LayoutNode::Layer {
                    children: &[leaf(palette, palette_width, 0), palette_content],
                },
                SPACE,
            ];
            let toolbox = LayoutNode::Strip {
                axis: StripAxis::Vertical,
                stretch_child: 1,
                gap: 0,
                children: &palette_area,
            };
            inset(
                1,
                1,
                LayoutNode::Strip {
                    axis: StripAxis::Vertical,
                    stretch_child: 1,
                    gap: 0,
                    children: &doc_rows,
                },
                |doc_content| {
                    let columns = [
                        toolbox,
                        LayoutNode::Layer {
                            children: &[leaf(doc, 0, 0), doc_content],
                        },
                        inspector,
                    ];
                    let editing = LayoutNode::Strip {
                        axis: StripAxis::Horizontal,
                        stretch_child: 1,
                        gap: 5,
                        children: &columns,
                    };
                    let regions = [toolbar, editing, footer];
                    inset(
                        5,
                        4,
                        LayoutNode::Strip {
                            axis: StripAxis::Vertical,
                            stretch_child: 1,
                            gap: 4,
                            children: &regions,
                        },
                        |work| {
                            MeasuredLayout::measure(&LayoutNode::Layer {
                                children: &[
                                    leaf(desktop, 0, 0),
                                    LayoutNode::Strip {
                                        axis: StripAxis::Vertical,
                                        stretch_child: 1,
                                        gap: 0,
                                        children: &[LayoutNode::Layer { children: &head }, work],
                                    },
                                ],
                            })
                        },
                    )
                },
            )
        })
    })?;

    let command_menus = b.command_menus;
    let mut selection = HAND;
    let mut name = "Lantern";
    let mut shown = true;
    let mut palette_shown = true;
    let mut pending_discard = None;
    let handle = move |event: WidgetMessage,
                       scene: &mut Scene,
                       widgets: &mut Widgets|
          -> Result<(), WidgetError> {
        let (code, confirmed) = match event {
            WidgetMessage::DialogResolved { node, outcome } if node == discard.root => {
                let Some(code) = pending_discard
                    .take()
                    .filter(|_| outcome == DialogOutcome::Accepted)
                else {
                    return Ok(());
                };
                (code, true)
            }
            WidgetMessage::Control(event) => {
                let Some(code) = event.control.0.checked_sub(CONTROL_BASE) else {
                    return Ok(());
                };
                if event.change == ControlChange::Activated {
                    if let Some(&menu) = command_menus.get(&code) {
                        widgets.close_overlay(scene, menu)?;
                    }
                    (studio::command(code), false)
                } else if matches!(
                    code,
                    studio::GRID | studio::BRUSH | studio::INK_BLACK | studio::INK_WHITE
                ) {
                    edit_document(widgets, scene, canvas, |doc| {
                        studio::Studio::tool_change(code, event.change, doc)
                    });
                    (0, false)
                } else {
                    return Ok(());
                }
            }
            WidgetMessage::Custom { code, .. } => (code, false),
            _ => return Ok(()),
        };
        if shown
            && !confirmed
            && matches!(code, NEW | REVERT | CLOSE)
            && widgets
                .custom_widget::<Document>(scene, canvas)
                .is_some_and(|doc| doc.dirty)
        {
            discard.open(scene, widgets, code)?;
            pending_discard = Some(code);
            return Ok(());
        }
        match code {
            ABOUT => return widgets.open_overlay(scene, about),
            OK => return widgets.close_overlay(scene, about),
            CLOSE => {
                shown = false;
                scene.set_visible(doc, false)?;
                return studio.sync(scene, widgets, canvas, false);
            }
            PALETTE => {
                palette_shown = !palette_shown;
                scene.set_visible(palette, palette_shown)?;
                widgets.set_label(
                    scene,
                    palette_toggle,
                    if palette_shown {
                        "Hide Palette"
                    } else {
                        "Show Palette"
                    }
                    .to_owned(),
                )?;
                return Ok(());
            }
            NEW | REVERT => {
                name = if code == NEW { "Untitled" } else { "Lantern" };
                shown = true;
                scene.set_visible(doc, true)?;
                if code == NEW {
                    edit_document(widgets, scene, canvas, Document::new_blank);
                } else {
                    edit_document(widgets, scene, canvas, Document::revert);
                }
            }
            id if (TOOL_BASE..TOOL_BASE + TOOLS.len() as u32).contains(&id) => {
                let next = (id - TOOL_BASE) as usize;
                if let Some(tool) = TOOLS[next].1
                    && next != selection
                {
                    widgets.edit_custom::<Button, _>(scene, tools[selection], |button| {
                        button.selected = false
                    });
                    widgets.edit_custom::<Button, _>(scene, tools[next], |button| {
                        button.selected = true
                    });
                    selection = next;
                    edit_document(widgets, scene, canvas, |doc| doc.tool = tool);
                }
                return studio.sync(scene, widgets, canvas, shown);
            }
            _ if !shown => return Ok(()),
            0 => {} // Document emits this after a pointer or keyboard view change.
            studio::NAVIGATE => {
                if let Some(target) = studio.target(scene, widgets) {
                    edit_document(widgets, scene, canvas, |doc| {
                        doc.center_on(target.x, target.y)
                    });
                }
            }
            UNDO | CLEAR_IMAGE | FILL | INVERT | FLIP_H | FLIP_V | ZOOM_IN | ZOOM_OUT
            | ACTUAL_SIZE | PAN_LEFT | PAN_RIGHT | PAN_UP | PAN_DOWN => {
                edit_document(widgets, scene, canvas, |doc| match code {
                    UNDO => doc.undo(),
                    CLEAR_IMAGE | FILL => doc.fill(code == FILL),
                    INVERT => doc.invert(),
                    FLIP_H | FLIP_V => doc.flip(code == FLIP_H),
                    ZOOM_IN | ZOOM_OUT => {
                        doc.zoom_at(code == ZOOM_IN, None);
                    }
                    ACTUAL_SIZE => doc.reset_view(),
                    PAN_LEFT => doc.pan(24, 0),
                    PAN_RIGHT => doc.pan(-24, 0),
                    PAN_UP => doc.pan(0, 24),
                    PAN_DOWN => doc.pan(0, -24),
                    _ => unreachable!(),
                });
            }
            _ => return Ok(()),
        }
        let Some(document) = widgets.custom_widget::<Document>(scene, canvas) else {
            return Ok(());
        };
        let (zoom, offset, black) = (document.zoom, document.offset, document.foreground_black);
        widgets.set_label(scene, title, format!("{name} ({zoom}:1)"))?;
        widgets.edit_custom::<Chrome, _>(scene, swatch, |item| *item = Chrome::Swatch(black));
        for (track, vertical, offset) in [(horizontal, false, offset.x), (vertical, true, offset.y)]
        {
            let position = (50 - offset / (4 * zoom)).clamp(0, 100);
            widgets.edit_custom::<Chrome, _>(scene, track, |item| {
                *item = Chrome::Track { vertical, position }
            });
        }
        studio.sync(scene, widgets, canvas, shown)
    };
    Ok((layout, Box::new(handle)))
}

fn edit_document(
    widgets: &mut Widgets,
    scene: &mut Scene,
    node: NodeId,
    edit: impl FnOnce(&mut Document),
) {
    widgets.edit_custom::<Document, _>(scene, node, edit);
}

const fn ui(value: u32) -> u32 {
    (value as f64 * Widgets::PIXEL_STUDIO_SCALE + 0.5) as u32
}

fn leaf(node: NodeId, width: u32, height: u32) -> LayoutNode<'static> {
    LayoutNode::Leaf {
        node,
        preferred: LogicalSize {
            width: ui(width),
            height: ui(height),
        },
    }
}

fn inset<R>(x: u32, y: u32, node: LayoutNode<'_>, f: impl FnOnce(LayoutNode<'_>) -> R) -> R {
    let row = [SPACE, node, SPACE];
    let col = [
        SPACE,
        LayoutNode::Strip {
            axis: StripAxis::Horizontal,
            stretch_child: 1,
            gap: ui(x),
            children: &row,
        },
        SPACE,
    ];
    f(LayoutNode::Strip {
        axis: StripAxis::Vertical,
        stretch_child: 1,
        gap: ui(y),
        children: &col,
    })
}

struct Builder<'a> {
    scene: &'a mut Scene,
    widgets: &'a mut Widgets,
    root: NodeId,
    next: u32,
    command_menus: BTreeMap<u32, NodeId>,
}

impl Builder<'_> {
    fn custom(
        &mut self,
        parent: Option<NodeId>,
        widget: impl CustomWidget,
        active: bool,
    ) -> Result<NodeId, Box<dyn Error>> {
        let node = self.scene.panel_node(
            parent.or(Some(self.root)),
            EMPTY,
            [true, active, active],
            CLEAR,
        )?;
        self.widgets.bind_custom(self.scene, node, widget)?;
        Ok(node)
    }

    fn label(&mut self, parent: Option<NodeId>, text: &str) -> Result<NodeId, Box<dyn Error>> {
        self.aligned_label(parent, text, LabelAlign::Center)
    }

    fn left_label(&mut self, parent: Option<NodeId>, text: &str) -> Result<NodeId, Box<dyn Error>> {
        self.aligned_label(parent, text, LabelAlign::Left)
    }

    fn aligned_label(
        &mut self,
        parent: Option<NodeId>,
        text: &str,
        align: LabelAlign,
    ) -> Result<NodeId, Box<dyn Error>> {
        let node = self.scene.panel_node(
            parent.or(Some(self.root)),
            EMPTY,
            [true, false, false],
            CLEAR,
        )?;
        self.widgets
            .bind(self.scene, node, Widget::Label { text: text.into() })?;
        self.widgets.format_label(
            self.scene,
            node,
            LabelFormat {
                layout: LabelLayout {
                    align,
                    ..LabelLayout::default()
                },
                icon: None,
            },
        )?;
        Ok(node)
    }

    fn button(
        &mut self,
        parent: Option<NodeId>,
        text: &str,
        command: Option<u32>,
    ) -> Result<NodeId, Box<dyn Error>> {
        let id = command.unwrap_or_else(|| {
            self.next += 1;
            self.next
        });
        self.control(
            parent,
            text,
            id,
            ControlKind::Button(ButtonStyle::Secondary),
            command.is_some(),
        )
    }

    fn control(
        &mut self,
        parent: Option<NodeId>,
        text: &str,
        id: u32,
        kind: ControlKind,
        enabled: bool,
    ) -> Result<NodeId, Box<dyn Error>> {
        let node =
            self.scene
                .panel_node(parent.or(Some(self.root)), EMPTY, [true, true, true], CLEAR)?;
        self.widgets.bind(
            self.scene,
            node,
            Widget::Control {
                id: control_id(id),
                label: text.into(),
                skin: None,
                spec: ControlSpec { enabled, kind },
            },
        )?;
        Ok(node)
    }

    fn heading(&mut self, text: &str) -> Result<NodeId, Box<dyn Error>> {
        self.next += 1;
        self.button(None, text, Some(self.next))
    }

    fn menu_bar(&mut self) -> Result<(NodeId, [NodeId; 7]), Box<dyn Error>> {
        let chrome = self.custom(None, Chrome::MenuBar, false)?;
        let apple = self.heading("")?;
        let mut rows = [0; 16];
        for (y, &bits) in chrome::APPLE.iter().enumerate() {
            rows[y + 2] = bits << 2;
        }
        self.widgets.set_icon(
            self.scene,
            apple,
            Some(IconStyle {
                icon: Icon::from_rows(rows),
                side: ui(16) as u16,
                tint: None,
            }),
        )?;
        self.widgets
            .set_accessible_name(self.scene, apple, "Apple menu".into())?;
        Ok((
            chrome,
            [
                apple,
                self.heading("File")?,
                self.heading("Edit")?,
                self.heading("Mode")?,
                self.heading("Image")?,
                self.heading("Select")?,
                self.heading("Window")?,
            ],
        ))
    }

    fn overlay(&mut self, kind: OverlayKind) -> Result<NodeId, Box<dyn Error>> {
        let root = self
            .scene
            .panel_node(None, EMPTY, [false, false, false], CLEAR)?;
        self.widgets.bind(self.scene, root, Widget::Overlay(kind))?;
        Ok(root)
    }

    fn menu(
        &mut self,
        anchor: NodeId,
        width: u32,
        entries: &[Entry],
        side: bool,
    ) -> Result<Option<NodeId>, Box<dyn Error>> {
        let root = self.overlay(OverlayKind::Menu)?;
        let mut rows = Vec::new();
        let mut children = Vec::new();
        let mut palette = None;
        for entry in entries {
            match *entry {
                Entry::Rule => {
                    let node =
                        self.scene
                            .panel_node(Some(root), EMPTY, [true, false, false], CLEAR)?;
                    self.widgets.bind(self.scene, node, Widget::Separator)?;
                    rows.push(leaf(node, width, 8));
                }
                Entry::Item(label, command) => {
                    let node = self.button(Some(root), label, command)?;
                    if let Some(command) = command {
                        self.command_menus.insert(command, root);
                    }
                    if command == Some(PALETTE) {
                        palette = Some(node);
                    }
                    rows.push(leaf(node, width, 16));
                }
                Entry::Submenu(label, entries) => {
                    self.next += 1;
                    let node = self.button(Some(root), label, Some(self.next))?;
                    rows.push(leaf(node, width, 16));
                    children.push((node, entries));
                }
            }
        }
        self.widgets.layout_overlay(
            self.scene,
            root,
            if side {
                OverlayPlacement::Side(anchor)
            } else {
                OverlayPlacement::Anchor(anchor)
            },
            MeasuredLayout::measure(&LayoutNode::Column {
                children: &rows,
                gap: 0,
            })?,
        )?;
        self.widgets.bind_menu_button(self.scene, anchor, root)?;
        for (trigger, entries) in children {
            self.menu(trigger, 120, entries, true)?;
        }
        Ok(palette)
    }

    fn menus(&mut self, headings: &[NodeId; 7]) -> Result<NodeId, Box<dyn Error>> {
        use Entry::{Item as I, Rule as R, Submenu as S};
        let file = [
            I("New…       ⌘N", Some(NEW)),
            I("Open…      ⌘O", None),
            I("Open As…", None),
            R,
            I("Close      ⌘W", Some(CLOSE)),
            I("Save       ⌘S", None),
            I("Save As…", None),
            I("Revert", Some(REVERT)),
            R,
            I("Acquire", None),
            I("Export", None),
            R,
            I("Page Setup…", None),
            I("Print…     ⌘P", None),
            R,
            I("Quit       ⌘Q", None),
        ];
        let edit = [
            I("Undo          ⌘Z", Some(UNDO)),
            R,
            I("Cut           ⌘X", None),
            I("Copy          ⌘C", None),
            I("Paste         ⌘V", None),
            I("Paste Into", None),
            I("Paste Behind", None),
            I("Clear", Some(CLEAR_IMAGE)),
            I("Fill…", Some(FILL)),
            I("Crop", None),
            R,
            I("Define Brush", None),
            I("Define Pattern", None),
            R,
            I("Paste Controls…", None),
            R,
            I("Preferences…  ⌘K", None),
        ];
        let mode = [
            I("✓ Bitmap", None),
            I("Gray Scale", None),
            I("Indexed Color…", None),
            I("RGB Color", None),
            I("CMYK Color", None),
            I("HSL Color", None),
            I("HSB Color", None),
            I("Multichannel", None),
            R,
            I("Color Table      ▸", None),
            R,
            I("Channel          ▸", None),
            I("Video Alpha      ▸", None),
            R,
            I("New Channel", None),
            I("Delete Channel", None),
            R,
            I("Split Channels", None),
            I("Merge Channels…", None),
        ];
        let image = [
            S(
                "Map          ▸",
                &[
                    I("Invert", Some(INVERT)),
                    I("Equalize", None),
                    I("Threshold…", None),
                ],
            ),
            I("Adjust       ▸", None),
            R,
            I("Filter       ▸", None),
            I("Last Filter   ⌘F", None),
            R,
            I("Calculate    ▸", None),
            R,
            S(
                "Flip         ▸",
                &[I("Horizontal", Some(FLIP_H)), I("Vertical", Some(FLIP_V))],
            ),
            I("Rotate       ▸", None),
            I("Effects      ▸", None),
            R,
            I("Resize…", None),
            I("Resample…", None),
            R,
            I("Trap…", None),
        ];
        let select = [
            I("All             ⌘A", None),
            I("None            ⌘D", None),
            I("Inverse", None),
            R,
            I("Grow            ⌘G", None),
            I("Similar", None),
            R,
            I("Fringe…", None),
            I("Feather…", None),
            R,
            I("Defringe…", None),
            R,
            I("Hide Edges      ⌘H", None),
            R,
            I("Selection→Alpha", None),
            I("Alpha→Selection", None),
        ];
        let window = [
            I("New Window", None),
            R,
            I("Zoom In        ⌘+", Some(ZOOM_IN)),
            I("Zoom Out       ⌘−", Some(ZOOM_OUT)),
            I("Zoom Factor…", None),
            R,
            I("Hide Rulers    ⌘R", None),
            I("Hide Palette", Some(PALETTE)),
            I("Hide Brushes", None),
            R,
            I("Histogram…", None),
            R,
            I("Lantern (1:1)", None),
        ];
        let mut palette = None;
        for (&heading, (width, entries)) in headings.iter().zip([
            (173, &[I("About PixelUI…", Some(ABOUT))][..]),
            (114, &file),
            (144, &edit),
            (144, &mode),
            (120, &image),
            (139, &select),
            (140, &window),
        ]) {
            palette = self.menu(heading, width, entries, false)?.or(palette);
        }
        self.widgets.bind_menu_bar(self.scene, headings)?;
        Ok(palette.expect("Window menu contains the palette toggle"))
    }
}

enum Entry {
    Item(&'static str, Option<u32>),
    Rule,
    Submenu(&'static str, &'static [Entry]),
}
