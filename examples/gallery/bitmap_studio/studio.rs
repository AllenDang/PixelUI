//! Task-oriented furniture around the classic document window.

use pixelui::{
    controls::{ControlAction, ControlChange, ControlKind, RadioGroup, SteppedValue},
    input::{Input, Key, Phase, PointerButton, Shortcut},
    layout::{LayoutNode, MeasuredLayout, StripAxis},
    raster::Pixmap,
    scene::{NodeId, PointPx, RectPx, Scene},
    widgets::{
        CustomAccessibility, CustomAction, CustomEvent, CustomPaint, CustomResponse, CustomRole,
        CustomWidget, DialogOutcome, Image, OverlayKind, OverlayPlacement, WidgetError, Widgets,
    },
};
use std::error::Error;

use super::{
    ACTUAL_SIZE, Builder, CONTROL_BASE, NEW, SPACE, Tool, UNDO, ZOOM_IN, ZOOM_OUT,
    chrome::{BLACK, CAUTION, Chrome, MIST, OAT, SAGE, WHITE, unit},
    control_id,
    document::{Document, PREVIEW, SIZE},
    inset, leaf, ui,
};

const QUICK_NEW: u32 = 30;
const QUICK_UNDO: u32 = 31;
const QUICK_ZOOM_OUT: u32 = 32;
const QUICK_ZOOM_IN: u32 = 33;
const QUICK_ACTUAL: u32 = 34;
pub(super) const GRID: u32 = 35;
pub(super) const INK_BLACK: u32 = 36;
pub(super) const INK_WHITE: u32 = 37;
pub(super) const BRUSH: u32 = 38;
const COMMIT_DISCARD: u32 = 39;
const CANCEL_DISCARD: u32 = 40;
pub(super) const NAVIGATE: u32 = 41;

pub(super) fn command(id: u32) -> u32 {
    match id {
        QUICK_NEW => NEW,
        QUICK_UNDO => UNDO,
        QUICK_ZOOM_OUT => ZOOM_OUT,
        QUICK_ZOOM_IN => ZOOM_IN,
        QUICK_ACTUAL => ACTUAL_SIZE,
        _ => id,
    }
}

fn strip<'a>(
    axis: StripAxis,
    children: &'a [LayoutNode<'a>],
    stretch_child: usize,
    gap: u32,
) -> LayoutNode<'a> {
    LayoutNode::Strip {
        axis,
        children,
        stretch_child,
        gap: ui(gap),
    }
}

pub(super) struct Studio {
    bar: NodeId,
    wordmark: NodeId,
    new: NodeId,
    undo: NodeId,
    right: NodeId,
    navigator: NodeId,
    preview: NodeId,
    empty: NodeId,
    image_info: NodeId,
    view: NodeId,
    zoom_out: NodeId,
    actual: NodeId,
    zoom_in: NodeId,
    grid: NodeId,
    ink: NodeId,
    black: NodeId,
    white: NodeId,
    brush: NodeId,
    status: NodeId,
    status_mark: NodeId,
    state: NodeId,
    hint: NodeId,
    revision: u64,
}

impl Studio {
    pub fn mount(b: &mut Builder<'_>, doc: &Document) -> Result<Self, Box<dyn Error>> {
        let bar = b.custom(None, Chrome::Tray(MIST), false)?;
        let wordmark = b.left_label(Some(bar), "PIXELUI  /  BITMAP STUDIO")?;
        let new = b.button(Some(bar), "New image", Some(QUICK_NEW))?;
        let undo = b.button(Some(bar), "Undo / Redo", Some(QUICK_UNDO))?;
        for (key, id) in [('n', QUICK_NEW), ('z', QUICK_UNDO)] {
            b.widgets.bind_shortcut(
                control_id(id),
                Shortcut::new(key, false).expect("Latin shortcut"),
            )?;
        }

        let right = b.custom(None, Chrome::Tray(OAT), false)?;
        let navigator = b.left_label(Some(right), "01  NAVIGATOR")?;
        let preview = b.custom(Some(right), Navigator::new(doc.thumbnail()?), true)?;
        let empty = b.label(Some(right), "No preview")?;
        let image_info = b.left_label(Some(right), "432 × 282 px  ·  1-bit")?;
        let view = b.left_label(Some(right), "02  VIEW")?;
        let zoom_out = b.button(Some(right), "−", Some(QUICK_ZOOM_OUT))?;
        let actual = b.button(Some(right), "100%", Some(QUICK_ACTUAL))?;
        let zoom_in = b.button(Some(right), "+", Some(QUICK_ZOOM_IN))?;
        for (node, name) in [
            (zoom_out, "Zoom out"),
            (actual, "Reset zoom"),
            (zoom_in, "Zoom in"),
        ] {
            b.widgets
                .set_accessible_name(b.scene, node, name.to_owned())?;
        }
        let grid = b.control(
            Some(right),
            "Pixel grid (4×+)",
            GRID,
            ControlKind::Check { checked: false },
            true,
        )?;
        let ink = b.left_label(Some(right), "03  INK & BRUSH")?;
        let black = b.control(
            Some(right),
            "Black",
            INK_BLACK,
            ControlKind::Radio {
                group: RadioGroup(CONTROL_BASE),
                selected: true,
            },
            true,
        )?;
        let white = b.control(
            Some(right),
            "White",
            INK_WHITE,
            ControlKind::Radio {
                group: RadioGroup(CONTROL_BASE),
                selected: false,
            },
            true,
        )?;
        let brush = b.control(
            Some(right),
            "Size",
            BRUSH,
            ControlKind::Stepper(SteppedValue {
                min: 1,
                max: 9,
                step: 2,
                value: doc.brush_size,
            }),
            true,
        )?;
        b.widgets
            .set_accessible_name(b.scene, brush, "Brush size in pixels".into())?;

        let status = b.custom(None, Chrome::Tray(SAGE), false)?;
        let status_mark = b.custom(Some(status), Chrome::Mark(None), false)?;
        let state = b.left_label(Some(status), "")?;
        let hint = b.left_label(Some(status), "")?;
        Ok(Self {
            bar,
            wordmark,
            new,
            undo,
            right,
            navigator,
            preview,
            empty,
            image_info,
            view,
            zoom_out,
            actual,
            zoom_in,
            grid,
            ink,
            black,
            white,
            brush,
            status,
            status_mark,
            state,
            hint,
            revision: doc.revision,
        })
    }

    pub fn with_layout<R>(
        &self,
        f: impl FnOnce(LayoutNode<'_>, LayoutNode<'_>, LayoutNode<'_>) -> R,
    ) -> R {
        let bar = [
            leaf(self.wordmark, 124, 24),
            leaf(self.new, 84, 24),
            leaf(self.undo, 90, 24),
            SPACE,
        ];
        let top = strip(StripAxis::Horizontal, &bar, 0, 3);

        let preview_row = [
            SPACE,
            leaf(self.preview, PREVIEW.width, PREVIEW.height),
            SPACE,
        ];
        let preview = [
            LayoutNode::Row {
                children: &preview_row,
                gap: ui(6),
            },
            leaf(self.empty, 0, PREVIEW.height),
        ];
        let zoom = [
            leaf(self.zoom_out, 34, 24),
            leaf(self.actual, 68, 24),
            leaf(self.zoom_in, 34, 24),
        ];
        let ink = [leaf(self.black, 69, 24), leaf(self.white, 69, 24)];
        let inspector = [
            leaf(self.navigator, 162, 19),
            LayoutNode::Layer { children: &preview },
            leaf(self.image_info, 0, 21),
            leaf(self.view, 0, 21),
            strip(StripAxis::Horizontal, &zoom, 1, 3),
            leaf(self.grid, 0, 22),
            leaf(self.ink, 0, 21),
            strip(StripAxis::Horizontal, &ink, 1, 3),
            leaf(self.brush, 0, 24),
            SPACE,
        ];
        let status = [
            leaf(self.status_mark, 15, 23),
            leaf(self.state, 151, 23),
            leaf(self.hint, 66, 23),
        ];
        let bottom = [
            leaf(self.status, 0, 23),
            strip(StripAxis::Horizontal, &status, 2, 0),
        ];
        inset(
            4,
            4,
            strip(StripAxis::Vertical, &inspector, 9, 3),
            |inner| {
                let right = [leaf(self.right, 170, 0), inner];
                inset(3, 2, top, |commands| {
                    let header = [leaf(self.bar, 0, 30), commands];
                    f(
                        LayoutNode::Layer { children: &header },
                        LayoutNode::Layer { children: &right },
                        LayoutNode::Layer { children: &bottom },
                    )
                })
            },
        )
    }

    pub fn sync(
        &mut self,
        scene: &mut Scene,
        widgets: &mut Widgets,
        canvas: NodeId,
        shown: bool,
    ) -> Result<(), WidgetError> {
        let doc = widgets
            .custom_widget::<Document>(scene, canvas)
            .ok_or(WidgetError::UnknownNode { node: canvas })?;
        let (revision, zoom, tool, dirty, foreground_black, can_undo) = (
            doc.revision,
            doc.zoom,
            doc.tool,
            doc.dirty,
            doc.foreground_black,
            doc.can_undo(),
        );
        let preview = (shown && self.revision != revision)
            .then(|| doc.thumbnail())
            .transpose()?;
        scene.set_visible(self.preview, shown)?;
        scene.set_visible(self.empty, !shown)?;
        scene.set_visible(self.image_info, shown)?;
        if let Some(preview) = preview {
            widgets.edit_custom::<Navigator, _>(scene, self.preview, |navigator| {
                navigator.image = preview
            });
            self.revision = revision;
        }
        for (id, enabled) in [
            (QUICK_UNDO, shown && can_undo),
            (UNDO, shown && can_undo),
            (QUICK_ZOOM_OUT, shown && zoom > 1),
            (ZOOM_OUT, shown && zoom > 1),
            (QUICK_ZOOM_IN, shown && zoom < 16),
            (ZOOM_IN, shown && zoom < 16),
            (QUICK_ACTUAL, shown),
            (GRID, shown),
            (INK_BLACK, shown),
            (INK_WHITE, shown),
            (BRUSH, shown && matches!(tool, Tool::Brush | Tool::Eraser)),
        ] {
            let id = control_id(id);
            if widgets
                .state(id)
                .is_some_and(|spec| spec.enabled != enabled)
            {
                widgets.perform(scene, id, ControlAction::SetEnabled(enabled))?;
            }
        }
        if shown {
            let ink = control_id(if foreground_black {
                INK_BLACK
            } else {
                INK_WHITE
            });
            if widgets.state(ink).is_some_and(|spec| {
                matches!(
                    spec.kind,
                    ControlKind::Radio {
                        selected: false,
                        ..
                    }
                )
            }) {
                widgets.perform(scene, ink, ControlAction::Activate)?;
            }
        }
        let (mark, state, hint) = if !shown {
            (None, "No document", "Start with New image")
        } else {
            let hint = match tool {
                Tool::Hand => "Hand  /  Drag to pan",
                Tool::Zoom => "Zoom  /  Click to magnify",
                Tool::Eyedropper => "Eyedropper  /  Click to sample",
                Tool::Eraser => "Eraser  /  Drag to erase",
                Tool::Pencil => "Pencil  /  Draw single pixels",
                Tool::Brush => "Paintbrush  /  Drag to paint",
            };
            if dirty {
                (Some(CAUTION), "Unsaved changes", hint)
            } else {
                (None, "Ready", hint)
            }
        };
        if !matches!(widgets.custom_widget::<Chrome>(scene, self.status_mark), Some(Chrome::Mark(old)) if *old == mark)
        {
            widgets.edit_custom::<Chrome, _>(scene, self.status_mark, |badge| {
                *badge = Chrome::Mark(mark)
            });
        }
        widgets.set_label(scene, self.state, state.into())?;
        widgets.set_label(scene, self.hint, hint.into())?;
        widgets.set_label(
            scene,
            self.actual,
            if shown {
                format!("{}%", zoom * 100)
            } else {
                "—".into()
            },
        )
    }

    pub fn target(&self, scene: &Scene, widgets: &Widgets) -> Option<PointPx> {
        widgets
            .custom_widget::<Navigator>(scene, self.preview)
            .map(|navigator| navigator.target)
    }

    pub fn tool_change(id: u32, change: ControlChange, doc: &mut Document) {
        match (id, change) {
            (GRID, ControlChange::Checked(value)) => doc.show_grid = value,
            (BRUSH, ControlChange::Value(value)) => doc.brush_size = value,
            (INK_BLACK | INK_WHITE, ControlChange::Selected { .. }) => {
                doc.foreground_black = id == INK_BLACK
            }
            _ => {}
        }
    }
}

struct Navigator {
    image: Image,
    target: PointPx,
    pressed: bool,
    key: Option<Key>,
}

impl Navigator {
    const CENTER: PointPx = PointPx {
        x: SIZE.width as i32 / 2,
        y: SIZE.height as i32 / 2,
    };

    fn new(image: Image) -> Self {
        Self {
            image,
            target: Self::CENTER,
            pressed: false,
            key: None,
        }
    }

    fn navigate(&mut self, target: PointPx) -> CustomResponse {
        self.target = target;
        CustomResponse::Emit {
            code: NAVIGATE,
            changed: true,
        }
    }
}

impl CustomWidget for Navigator {
    fn paint(&self, paint: &mut CustomPaint<'_, '_>) {
        let b = paint.bounds();
        let g = unit(paint.scale());
        let inset = if paint.focused() { 2 * g } else { g };
        let ext = self.image.extent();
        let preview =
            Pixmap::new(self.image.pixels(), ext, ext.width as usize).expect("validated preview");
        paint.fill(b, if paint.focused() { WHITE } else { BLACK });
        paint.blit_nearest(
            &preview,
            RectPx {
                left: b.left + inset,
                right: b.right - inset,
                top: b.top + inset,
                bottom: b.bottom - inset,
            },
        );
    }

    fn event(&mut self, event: CustomEvent) -> CustomResponse {
        match event {
            CustomEvent::Input(input) => match input.input {
                Input::PointerButton {
                    button: PointerButton::Primary,
                    phase: Phase::Pressed,
                } if input.hit => {
                    self.pressed = true;
                    CustomResponse::Handled
                }
                Input::PointerButton {
                    button: PointerButton::Primary,
                    phase: Phase::Released,
                } if std::mem::take(&mut self.pressed) => {
                    if let Some(point) = input.pointer.filter(|_| input.hit) {
                        let b = input.bounds;
                        let map = |p: i32, a: i32, b: i32, extent: u32| {
                            (((i64::from(p) - i64::from(a)) * i64::from(extent))
                                / (i64::from(b) - i64::from(a)).max(1))
                            .clamp(0, i64::from(extent) - 1) as i32
                        };
                        self.navigate(PointPx {
                            x: map(point.x, b.left, b.right, SIZE.width),
                            y: map(point.y, b.top, b.bottom, SIZE.height),
                        })
                    } else {
                        CustomResponse::Handled
                    }
                }
                Input::Key {
                    key: key @ (Key::Enter | Key::Space),
                    phase: Phase::Pressed,
                } if input.focused => {
                    self.key = Some(key);
                    CustomResponse::Handled
                }
                Input::Key {
                    key,
                    phase: Phase::Released,
                } if self.key == Some(key) => {
                    self.key = None;
                    self.navigate(Self::CENTER)
                }
                _ => CustomResponse::Ignored,
            },
            CustomEvent::Accessibility(CustomAction::Activate) => self.navigate(Self::CENTER),
            CustomEvent::FocusLost => {
                self.key = None;
                CustomResponse::Ignored
            }
            CustomEvent::CaptureLost => {
                self.pressed = false;
                CustomResponse::Ignored
            }
            _ => CustomResponse::Ignored,
        }
    }

    fn accessibility(&self) -> Option<CustomAccessibility<'_>> {
        Some(CustomAccessibility {
            name: "Navigator preview",
            role: CustomRole::Button,
        })
    }
}

pub(super) struct Discard {
    pub root: NodeId,
    message: NodeId,
}

impl Discard {
    pub fn mount(b: &mut Builder<'_>) -> Result<Self, Box<dyn Error>> {
        let root = b.overlay(OverlayKind::Dialog)?;
        b.widgets
            .set_accessible_name(b.scene, root, "Discard unsaved changes?".into())?;
        let panel = b.custom(Some(root), Chrome::Tray(OAT), false)?;
        let mark = b.custom(Some(panel), Chrome::Mark(Some(CAUTION)), false)?;
        let message = b.left_label(Some(panel), "Discard unsaved changes?")?;
        let detail = b.left_label(Some(panel), "These edits exist only in this window.")?;
        let cancel = b.button(Some(panel), "Cancel", Some(CANCEL_DISCARD))?;
        let discard = b.button(Some(panel), "Discard", Some(COMMIT_DISCARD))?;
        b.widgets
            .bind_dialog_button(b.scene, root, cancel, DialogOutcome::Cancelled)?;
        b.widgets
            .bind_dialog_button(b.scene, root, discard, DialogOutcome::Accepted)?;
        let title = [leaf(mark, 18, 25), leaf(message, 254, 25)];
        let actions = [SPACE, leaf(cancel, 82, 25), leaf(discard, 86, 25)];
        let rows = [
            strip(StripAxis::Horizontal, &title, 1, 0),
            leaf(detail, 272, 23),
            strip(StripAxis::Horizontal, &actions, 0, 6),
        ];
        let layout = inset(
            7,
            7,
            LayoutNode::Column {
                children: &rows,
                gap: ui(4),
            },
            |contents| {
                MeasuredLayout::measure(&LayoutNode::Layer {
                    children: &[leaf(panel, 0, 0), contents],
                })
            },
        )?;
        b.widgets
            .layout_overlay(b.scene, root, OverlayPlacement::Center, layout)?;
        Ok(Self { root, message })
    }

    pub fn open(
        &self,
        scene: &mut Scene,
        widgets: &mut Widgets,
        action: u32,
    ) -> Result<(), WidgetError> {
        let title = match action {
            NEW => "Discard changes and start a new image?",
            super::REVERT => "Discard changes and reload the sample?",
            _ => "Discard changes and close the image?",
        };
        widgets.set_label(scene, self.message, title.to_owned())?;
        widgets.open_overlay(scene, self.root)
    }
}
