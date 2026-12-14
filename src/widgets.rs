//! Basic themed controls, driven by typed scene input and rendered in software.

use std::fmt;

use crate::{
    controls::{
        ControlAction, ControlChange, ControlError, ControlId, ControlKind, ControlSpec, Controls,
        StepDirection, SteppedValue,
    },
    input::{Input, Key, Phase, PointerButton, Routing},
    raster::{ExtentPx, Pixel, Pixmap, RasterError, Rgb, SliceInsetsPx},
    scene::{NodeId, PointPx, RectPx, Rgba, Scene},
};

#[cfg(feature = "accessibility")]
mod a11y;
#[cfg(any(not(feature = "pixel-font-zh-hans"), test))]
mod bitmap;
mod calendar;
pub use calendar::{CivilDate, CivilError, CivilMonth, CivilTime, Weekday};
mod color;
pub use color::{ColorChange, ColorChannel, ColorDraft, ColorEdit};
mod composite;
pub use composite::{
    List, ListSelectionMode, OverlayKind, PixelCanvas, RowIndex, ScrollView, Texel, WidgetMessage,
};
mod dropdown;
pub use dropdown::DropdownSpec;
mod grid;
pub use grid::{GridItem, VirtualGrid};
mod label;
pub use label::{LabelAlign, LabelFormat, LabelIcon, LabelLayout, LabelOverflow};
mod list_rows;
mod menu;
mod metadata;
use crate::node_map::NodeMap;
pub use list_rows::{ListRow, ListRowKind};
use metadata::Metadata;
#[cfg(feature = "pixel-font-zh-hans")]
mod optional_font;
mod outline;
pub use outline::{
    OutlineAction, OutlineChange, OutlineError, OutlineItem, OutlineModel, OutlineRow,
};
mod outline_view;
pub use outline_view::OutlineView;
mod overlay;
pub use overlay::{DialogOutcome, OverlayPlacement};
mod pages;
pub use pages::{PageAction, PageChange, PageDeck, PageId, PageMode, PageSpec};
mod paint;
pub(crate) use paint::TextPainter;
mod pixel;
mod row_selection;
mod scroll;
pub use scroll::{ScrollAxis, ScrollOffsetPx, ScrollPort, ScrollSizePx, ScrollThumbPx};
mod scroll_area;
pub use scroll_area::ScrollArea;
mod splitter;
pub use splitter::Splitter;
mod table;
pub use table::{
    ColumnKey, RowKey, SortDirection, TableColumn, TableError, TableModel, TableRow, TableSort,
};
mod table_view;
pub use table_view::TableView;
mod text_backend;
#[cfg(feature = "text-widgets")]
mod text_field;
#[cfg(feature = "text-widgets")]
pub use text_field::TextField;
#[cfg(feature = "text-widgets")]
pub(crate) use text_field::TextMotion;
mod toolbar;
pub use toolbar::{ToolbarItem, ToolbarSpec};
mod tooltip;

const MAX_LABEL_BYTES: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    pub workspace: Rgb,
    pub text: Rgba,
    pub muted_text: Rgba,
    pub surface: Rgba,
    pub pressed: Rgba,
    pub accent: Rgba,
    pub track: Rgba,
    pub disabled: Rgba,
    pub font_size: u16,
    pub padding: u16,
    /// Pixel lettering: built-in 5×7 Latin letters and UI punctuation, or
    /// Fusion Pixel for Latin and Han when `pixel-font-zh-hans` is enabled.
    pub pixel_text: bool,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            workspace: Rgb {
                red: 49,
                green: 40,
                blue: 51,
            },
            text: color(255, 240, 219),
            muted_text: color(221, 199, 191),
            surface: color(103, 86, 104),
            pressed: color(79, 62, 84),
            accent: color(244, 176, 128),
            track: color(139, 116, 137),
            disabled: color(70, 60, 72),
            font_size: 12,
            padding: 7,
            pixel_text: true,
        }
    }
}

const fn color(red: u8, green: u8, blue: u8) -> Rgba {
    Rgba {
        red,
        green,
        blue,
        alpha: 255,
    }
}

/// An owned, tightly packed premultiplied RGBA image.
pub struct Image {
    extent: ExtentPx,
    pixels: Vec<Pixel>,
}

impl Image {
    pub fn new(extent: ExtentPx, pixels: Vec<Pixel>) -> Result<Self, WidgetError> {
        Pixmap::new(&pixels, extent, extent.width as usize)?;
        if extent.width == 0
            || extent.height == 0
            || u64::from(extent.width) * u64::from(extent.height) != pixels.len() as u64
        {
            return Err(WidgetError::InvalidImage);
        }
        Ok(Self { extent, pixels })
    }

    fn pixmap(&self) -> Result<Pixmap<'_>, RasterError> {
        Pixmap::new(&self.pixels, self.extent, self.extent.width as usize)
    }
}

pub struct Skin {
    image: Image,
    insets: SliceInsetsPx,
}

impl Skin {
    pub fn new(image: Image, insets: SliceInsetsPx) -> Result<Self, WidgetError> {
        let extent = image.extent;
        if u64::from(insets.left) + u64::from(insets.right) >= u64::from(extent.width)
            || u64::from(insets.top) + u64::from(insets.bottom) >= u64::from(extent.height)
        {
            return Err(RasterError::InvalidInsets { extent, insets }.into());
        }
        Ok(Self { image, insets })
    }
}

/// A determinate progress value in application-defined units, with `completed <= total`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub completed: u32,
    pub total: u32,
}

impl Progress {
    fn validate(self) -> Result<(), WidgetError> {
        if self.total == 0 || self.completed > self.total {
            Err(WidgetError::InvalidProgress)
        } else {
            Ok(())
        }
    }
}

/// A static status classification, separate from its application-supplied text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusKind {
    Info,
    Success,
    Warning,
    Error,
    Empty,
}

/// A retained group panel; child geometry and interaction come from ordinary scene nodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupKind {
    Form,
    Section,
    TabStrip,
    TabPage,
    Toolbar,
}

pub enum Widget {
    Label {
        text: String,
    },
    Tooltip {
        text: String,
    },
    /// Horizontal pixel rule. Bind to a noninteractive node.
    Separator,
    Group {
        label: String,
        kind: GroupKind,
    },
    Image(Image),
    List(List),
    VirtualGrid(Box<VirtualGrid>),
    ScrollArea(Box<ScrollArea>),
    Table(Box<TableView>),
    Outline(Box<OutlineView>),
    Splitter(Splitter),
    PixelCanvas(PixelCanvas),
    Overlay(OverlayKind),
    /// Another view of the same button, check, toggle, or radio command.
    CommandItem {
        id: ControlId,
    },
    Progress {
        label: String,
        value: Progress,
    },
    Spinner {
        label: String,
    },
    Status {
        label: String,
        kind: StatusKind,
    },
    Swatch {
        label: String,
        color: Rgba,
    },
    #[cfg(feature = "text-widgets")]
    TextField(Box<TextField>),
    Control {
        id: ControlId,
        spec: ControlSpec,
        label: String,
        skin: Option<Skin>,
    },
}

#[derive(Debug)]
pub enum WidgetError {
    UnknownNode {
        node: NodeId,
    },
    DuplicateNode {
        node: NodeId,
    },
    InvalidImage,
    InvalidLabel,
    NotLabeled {
        node: NodeId,
    },
    InvalidTheme,
    InvalidList,
    InvalidTableGeometry,
    InvalidGrid,
    InvalidSplitter {
        node: NodeId,
    },
    InvalidScrollArea {
        node: NodeId,
    },
    InvalidSplitShare,
    InvalidPages,
    UnknownPage {
        page: PageId,
    },
    WrongPageMode,
    FullPageHistory,
    InvalidDropdown {
        trigger: ControlId,
    },
    InvalidZoom,
    InvalidProgress,
    NotProgress {
        node: NodeId,
    },
    NotSwatch {
        node: NodeId,
    },
    NotOverlay {
        node: NodeId,
    },
    NotCanvas {
        node: NodeId,
    },
    OverlayBusy,
    InvalidOverlayLayout {
        node: NodeId,
    },
    InvalidTooltip {
        node: NodeId,
    },
    InvalidCommand {
        id: ControlId,
    },
    InvalidToolbar {
        node: NodeId,
    },
    Scene(crate::scene::SceneError),
    Raster(RasterError),
    Control(ControlError),
    #[cfg(feature = "text-widgets")]
    NotTextField {
        node: NodeId,
    },
    #[cfg(feature = "text-widgets")]
    InvalidSearchSuggestions {
        field: NodeId,
        list: NodeId,
    },
    #[cfg(feature = "text-widgets")]
    Text(crate::text::TextError),
}

impl fmt::Display for WidgetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for WidgetError {}

impl From<RasterError> for WidgetError {
    fn from(error: RasterError) -> Self {
        Self::Raster(error)
    }
}

impl From<ControlError> for WidgetError {
    fn from(error: ControlError) -> Self {
        Self::Control(error)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WidgetEvent {
    pub node: NodeId,
    pub control: ControlId,
    pub change: ControlChange,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PointerPress {
    node: NodeId,
    step: Option<StepDirection>,
}

pub struct Widgets {
    theme: Theme,
    by_node: NodeMap<Widget>,
    label_formats: Metadata<NodeId, LabelFormat>,
    dropdowns: Metadata<ControlId, dropdown::Dropdown>,
    dropdown_scale: f64,
    scroll_areas: Vec<NodeId>,
    // One node per successful control registration, in its dense slot order.
    control_nodes: Vec<NodeId>,
    controls: Controls,
    pressed: Option<PointerPress>,
    key_press: Option<(Key, NodeId)>,
    list_press: Option<(NodeId, RowIndex)>,
    canvas_drag: Option<NodeId>,
    overlay: Option<NodeId>,
    overlay_layouts: Metadata<NodeId, overlay::OverlayLayout>,
    dialog_buttons: Metadata<NodeId, (NodeId, DialogOutcome)>,
    command_items: Metadata<ControlId, Vec<NodeId>>,
    menu_buttons: Metadata<NodeId, NodeId>,
    context_menus: Metadata<NodeId, NodeId>,
    menu_parents: Vec<menu::MenuParent>,
    menu_point: Option<PointPx>,
    shortcuts: Metadata<crate::input::Shortcut, ControlId>,
    toolbars: Vec<toolbar::Toolbar>,
    tooltips: Metadata<NodeId, tooltip::Tooltip>,
    help: tooltip::HoverHelp,
    spinner_nodes: Vec<NodeId>,
    spinner_step: u8,
    spinner_due: Option<std::time::Instant>,
    #[cfg(feature = "accessibility")]
    accessible_names: Metadata<NodeId, String>,
}

impl Widgets {
    pub fn new(theme: Theme) -> Result<Self, WidgetError> {
        if !(1..=256).contains(&theme.font_size) {
            return Err(WidgetError::InvalidTheme);
        }
        Ok(Self {
            theme,
            by_node: NodeMap::new(),
            label_formats: Metadata::new(),
            dropdowns: Metadata::new(),
            dropdown_scale: 1.,
            scroll_areas: Vec::new(),
            control_nodes: Vec::new(),
            controls: Controls::default(),
            pressed: None,
            key_press: None,
            list_press: None,
            canvas_drag: None,
            overlay: None,
            overlay_layouts: Metadata::new(),
            dialog_buttons: Metadata::new(),
            command_items: Metadata::new(),
            menu_buttons: Metadata::new(),
            context_menus: Metadata::new(),
            menu_parents: Vec::new(),
            menu_point: None,
            shortcuts: Metadata::new(),
            toolbars: Vec::new(),
            tooltips: Metadata::new(),
            help: tooltip::HoverHelp::default(),
            spinner_nodes: Vec::new(),
            spinner_step: 0,
            spinner_due: None,
            #[cfg(feature = "accessibility")]
            accessible_names: Metadata::new(),
        })
    }

    /// Labels/images should use noninteractive nodes; controls use hit-testable, focusable nodes.
    pub fn bind(&mut self, scene: &Scene, node: NodeId, widget: Widget) -> Result<(), WidgetError> {
        if scene.widget_bounds(node).is_none() {
            return Err(WidgetError::UnknownNode { node });
        }
        if self.by_node.contains_key(&node) {
            return Err(WidgetError::DuplicateNode { node });
        }
        match &widget {
            Widget::CommandItem { id } => {
                if !self.controls.state(*id).is_some_and(|s| {
                    matches!(
                        s.kind,
                        ControlKind::Button(_)
                            | ControlKind::Check { .. }
                            | ControlKind::Toggle { .. }
                            | ControlKind::Radio { .. }
                    )
                }) || self.dropdowns.contains_key(id)
                {
                    return Err(WidgetError::InvalidCommand { id: *id });
                }
                self.command_items.get_or_insert_default(*id).push(node);
            }
            Widget::Label { text } | Widget::Tooltip { text } => Self::check_label(text)?,
            Widget::Swatch { label, .. } => Self::check_label(label)?,
            Widget::Status { label, .. } => Self::check_label(label)?,
            Widget::Group { label, .. } => Self::check_label(label)?,
            Widget::ScrollArea(area) => {
                area.validate(scene, node)?;
                let index = self
                    .scroll_areas
                    .partition_point(|&existing| existing < node);
                self.scroll_areas.insert(index, node);
            }
            Widget::Splitter(split) => {
                if !scene.widget_spec(node).is_some_and(|spec| {
                    spec.parent == Some(split.container) && spec.focusable && spec.hit_testable
                }) {
                    return Err(WidgetError::InvalidSplitter { node });
                }
            }
            Widget::Spinner { label } => {
                Self::check_label(label)?;
                self.spinner_nodes.push(node);
            }
            Widget::Control {
                id, spec, label, ..
            } => {
                Self::check_label(label)?;
                self.controls.insert(*id, *spec)?;
                self.control_nodes.push(node);
            }
            Widget::Progress { label, value } => {
                Self::check_label(label)?;
                value.validate()?;
            }
            Widget::Separator
            | Widget::Image(_)
            | Widget::List(_)
            | Widget::Table(_)
            | Widget::VirtualGrid(_)
            | Widget::Outline(_)
            | Widget::PixelCanvas(_)
            | Widget::Overlay(_) => {}
            #[cfg(feature = "text-widgets")]
            Widget::TextField(_) => {}
        }
        self.by_node.push(node, widget);
        Ok(())
    }

    pub fn state(&self, id: ControlId) -> Option<ControlSpec> {
        self.controls.state(id)
    }

    fn control_node(&self, id: ControlId) -> Option<NodeId> {
        self.control_nodes.get(self.controls.slot(id)?).copied()
    }

    /// Returns the next spinner deadline and whether this tick produced damage.
    pub(crate) fn animate_spinners(
        &mut self,
        scene: &mut Scene,
        now: std::time::Instant,
        window_visible: bool,
    ) -> Option<(std::time::Instant, bool)> {
        use std::time::Duration;
        if !window_visible || self.spinner_nodes.is_empty() {
            self.spinner_due = None;
            return None;
        }
        self.spinner_nodes
            .retain(|&node| scene.widget_bounds(node).is_some());
        if !self
            .spinner_nodes
            .iter()
            .any(|&node| scene.widget_clip(node).is_some())
        {
            self.spinner_due = None;
            return None;
        }
        let due = self
            .spinner_due
            .get_or_insert_with(|| now + Duration::from_millis(125));
        let repaint = now >= *due;
        if repaint {
            *due = now + Duration::from_millis(125);
            self.spinner_step = (self.spinner_step + 1) % 8;
            for &node in &self.spinner_nodes {
                scene.invalidate_content(node);
            }
        }
        Some((*due, repaint))
    }

    /// Replaces the displayed label, including its default accessibility name.
    pub fn set_label(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        label: String,
    ) -> Result<(), WidgetError> {
        if scene.widget_bounds(node).is_none() {
            return Err(WidgetError::UnknownNode { node });
        }
        let old = match self.by_node.get_mut(&node) {
            Some(Widget::Label { text } | Widget::Tooltip { text }) => text,
            Some(
                Widget::Control { label, .. }
                | Widget::Progress { label, .. }
                | Widget::Spinner { label }
                | Widget::Status { label, .. }
                | Widget::Group { label, .. }
                | Widget::Swatch { label, .. },
            ) => label,
            _ => return Err(WidgetError::NotLabeled { node }),
        };
        Self::check_label(&label)?;
        if *old != label {
            *old = label;
            scene.invalidate_content(node);
            if let Some((id, _, _)) = self.control_parts(node) {
                self.invalidate_command_items(scene, id);
            }
        }
        Ok(())
    }

    /// Updates a passive progress node and repaints it only if its value changed.
    pub fn set_progress(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        value: Progress,
    ) -> Result<(), WidgetError> {
        if scene.widget_bounds(node).is_none() {
            return Err(WidgetError::UnknownNode { node });
        }
        let Some(Widget::Progress {
            value: previous, ..
        }) = self.by_node.get_mut(&node)
        else {
            return Err(WidgetError::NotProgress { node });
        };
        value.validate()?;
        if *previous != value {
            *previous = value;
            scene.invalidate_content(node);
        }
        Ok(())
    }

    /// Changes the preview color of a passive swatch.
    pub fn set_swatch(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        color: Rgba,
    ) -> Result<(), WidgetError> {
        if scene.widget_bounds(node).is_none() {
            return Err(WidgetError::UnknownNode { node });
        }
        let Some(Widget::Swatch { color: old, .. }) = self.by_node.get_mut(&node) else {
            return Err(WidgetError::NotSwatch { node });
        };
        if *old != color {
            *old = color;
            scene.invalidate_content(node);
        }
        Ok(())
    }

    /// Applies a typed action and invalidates the affected visuals, including the old radio selection.
    pub fn perform(
        &mut self,
        scene: &mut Scene,
        id: ControlId,
        action: ControlAction,
    ) -> Result<WidgetEvent, WidgetError> {
        let node = self
            .control_node(id)
            .ok_or(ControlError::Unknown { control: id })?;
        if scene.widget_bounds(node).is_none() {
            return Err(WidgetError::UnknownNode { node });
        }
        let change = self.controls.apply(id, action)?;
        if matches!(action, ControlAction::SetEnabled(_)) {
            self.refresh_modal_restore(scene);
        }
        if action == ControlAction::SetEnabled(false) {
            if scene
                .focus()
                .is_some_and(|node| !self.accepts_input_owner(scene, node))
            {
                scene.set_focus(None)?;
            }
            if scene
                .capture_owner()
                .is_some_and(|node| !self.accepts_input_owner(scene, node))
            {
                scene.set_capture(None)?;
            }
            if self
                .pressed
                .is_some_and(|press| !self.accepts_input_owner(scene, press.node))
            {
                self.set_pressed(scene, None);
            }
            if self
                .key_press
                .is_some_and(|(_, node)| !self.accepts_input_owner(scene, node))
            {
                self.set_key_press(scene, None);
            }
        }
        if change != ControlChange::Unchanged {
            scene.invalidate_content(node);
            self.invalidate_command_items(scene, id);
        }
        if let ControlChange::Selected {
            previous: Some(previous),
        } = change
            && let Some(previous_node) = self.control_node(previous)
        {
            scene.invalidate_content(previous_node);
            self.invalidate_command_items(scene, previous);
        }
        let change = if action == ControlAction::Activate
            && !self.dropdowns.is_empty()
            && !self.dropdown_activated(scene, id, node)?
        {
            ControlChange::Unchanged
        } else {
            change
        };
        Ok(WidgetEvent {
            node,
            control: id,
            change,
        })
    }

    fn refresh_modal_restore(&self, scene: &mut Scene) {
        scene.update_modal_restore(|scene, node| {
            let source = match self.by_node.get(&node) {
                Some(Widget::CommandItem { id }) => self.control_node(*id),
                _ => None,
            };
            (self.accepts_input_owner(scene, node), source)
        });
    }

    pub(crate) fn accepts_input_owner(&self, scene: &Scene, node: NodeId) -> bool {
        if !scene.contains_node(node) {
            return false;
        }
        match self.by_node.get(&node) {
            Some(Widget::Control { id, .. } | Widget::CommandItem { id }) => {
                self.controls.state(*id).is_some_and(|state| state.enabled)
                    && self
                        .control_node(*id)
                        .is_some_and(|source| scene.contains_node(source))
            }
            _ => true,
        }
    }

    pub(crate) fn verify_nodes(&self, scene: &Scene) -> Result<(), WidgetError> {
        for &node in self.by_node.keys() {
            if scene.widget_bounds(node).is_none() {
                return Err(WidgetError::UnknownNode { node });
            }
        }
        Ok(())
    }

    pub(crate) fn input(
        &mut self,
        scene: &mut Scene,
        event: Input,
        route: Routing,
        pointer: Option<PointPx>,
        scale: f64,
    ) -> Result<Option<WidgetEvent>, WidgetError> {
        if route.focus_changed {
            self.set_key_press(scene, None);
        }
        match event {
            Input::WindowFocused { focused: false } => {
                self.set_pressed(scene, None);
                self.set_key_press(scene, None);
            }
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Pressed,
            } => {
                let pressed = pointer.and_then(|position| {
                    let node = scene.hit_test(position)?;
                    let (_, kind) = self.enabled(node)?;
                    if Some(node) != route.target {
                        return None;
                    }
                    let step = if matches!(kind, ControlKind::Stepper(_)) {
                        Some(
                            pixel::stepper_parts(scene.widget_bounds(node)?, scale)
                                .direction(position)?,
                        )
                    } else {
                        None
                    };
                    Some(PointerPress { node, step })
                });
                self.set_pressed(scene, pressed);
                if let Some(press) = pressed {
                    return self.track_slider(scene, press.node, pointer, scale);
                }
            }
            Input::PointerMoved { .. } => {
                if let Some(press) = self.pressed.filter(|p| Some(p.node) == route.target) {
                    return self.track_slider(scene, press.node, pointer, scale);
                }
            }
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Released,
            } => {
                let armed = self.pressed;
                self.set_pressed(scene, None);
                if let Some(press) = armed.filter(|p| Some(p.node) == route.target)
                    && let Some(position) =
                        pointer.filter(|&p| scene.hit_test(p) == Some(press.node))
                {
                    if let Some(direction) = press.step {
                        if let Some((id, ControlKind::Stepper(_))) = self.enabled(press.node)
                            && let Some(bounds) = scene.widget_bounds(press.node)
                            && pixel::stepper_parts(bounds, scale).direction(position)
                                == Some(direction)
                        {
                            return self.emit(scene, id, ControlAction::Step(direction));
                        }
                    } else {
                        return self.activate(scene, press.node);
                    }
                }
            }
            Input::Key { key, phase } => match (key, phase, route.target) {
                (Key::Enter | Key::Space, Phase::Pressed, Some(node))
                    if self.key_press.is_none()
                        && (matches!(self.by_node.get(&node), Some(Widget::List(_)))
                            || self.enabled(node).is_some_and(|(_, kind)| {
                                !matches!(kind, ControlKind::Slider(_) | ControlKind::Stepper(_))
                            })) =>
                {
                    self.set_key_press(scene, Some((key, node)));
                }
                (Key::Enter | Key::Space, Phase::Released, target) => {
                    let armed = self.set_key_press(scene, None);
                    if let Some((armed_key, node)) = armed
                        && key == armed_key
                        && target == Some(node)
                    {
                        return self.activate(scene, node);
                    }
                }
                (Key::Left | Key::Down | Key::Right | Key::Up, Phase::Pressed, Some(node)) => {
                    let forward = matches!(key, Key::Right | Key::Down);
                    if let Some((id, kind)) = self.enabled(node) {
                        if key == Key::Down && self.dropdowns.contains_key(&id) {
                            return self.activate(scene, node);
                        }
                        if matches!(kind, ControlKind::Slider(_) | ControlKind::Stepper(_)) {
                            let direction = if forward {
                                StepDirection::Increase
                            } else {
                                StepDirection::Decrease
                            };
                            return self.emit(scene, id, ControlAction::Step(direction));
                        }
                        if let Some((group, _)) = kind.choice() {
                            use crate::scene::FocusDirection;
                            let direction = if forward {
                                FocusDirection::Forward
                            } else {
                                FocusDirection::Backward
                            };
                            let next = scene.step_focus_filtered(direction, |scene, target| {
                                if !self.accepts_input_owner(scene, target) {
                                    return false;
                                }
                                self.enabled(target)
                                    .and_then(|(_, kind)| kind.choice())
                                    .is_some_and(|(next_group, _)| group == next_group)
                            });
                            self.set_key_press(scene, None);
                            if let Some(next) = next {
                                return self.activate(scene, next);
                            }
                        }
                    }
                }
                _ => {}
            },
            _ => {}
        }
        Ok(None)
    }

    fn control_parts(&self, node: NodeId) -> Option<(ControlId, &str, Option<&Skin>)> {
        match self.by_node.get(&node)? {
            Widget::Control {
                id, label, skin, ..
            } => Some((*id, label, skin.as_ref())),
            Widget::CommandItem { id } => match self.by_node.get(&self.control_node(*id)?)? {
                Widget::Control { label, .. } => Some((*id, label, None)),
                _ => None,
            },
            _ => None,
        }
    }

    fn invalidate_command_items(&self, scene: &mut Scene, id: ControlId) {
        for &node in self.command_items.get(&id).into_iter().flatten() {
            scene.invalidate_content(node);
        }
    }

    fn enabled(&self, node: NodeId) -> Option<(ControlId, ControlKind)> {
        let (id, _, _) = self.control_parts(node)?;
        let spec = self.controls.state(id)?;
        spec.enabled.then_some((id, spec.kind))
    }

    fn set_pressed(&mut self, scene: &mut Scene, next: Option<PointerPress>) {
        if self.pressed != next {
            if let Some(old) = self.pressed {
                scene.invalidate_content(old.node);
            }
            if let Some(next) = next {
                scene.invalidate_content(next.node);
            }
            self.pressed = next;
        }
    }

    fn set_key_press(
        &mut self,
        scene: &mut Scene,
        next: Option<(Key, NodeId)>,
    ) -> Option<(Key, NodeId)> {
        let old = self.key_press;
        if old != next {
            self.key_press = next;
            if let Some((_, node)) = old {
                scene.invalidate_content(node);
            }
            if let Some((_, node)) = next {
                scene.invalidate_content(node);
            }
        }
        old
    }

    fn activate(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
    ) -> Result<Option<WidgetEvent>, WidgetError> {
        if self.menu_button(scene, node)? {
            return Ok(None);
        }
        if let Some((id, kind)) = self.enabled(node)
            && !matches!(kind, ControlKind::Slider(_) | ControlKind::Stepper(_))
        {
            let event = self.emit(scene, id, ControlAction::Activate)?;
            if event.is_some()
                && matches!(self.by_node.get(&node), Some(Widget::CommandItem { .. }))
                && let Some(menu) = scene.modal_root()
                && matches!(
                    self.by_node.get(&menu),
                    Some(Widget::Overlay(OverlayKind::Menu))
                )
            {
                self.close_overlay(scene, menu)?;
            }
            Ok(event.map(|event| WidgetEvent { node, ..event }))
        } else {
            Ok(None)
        }
    }

    fn track_slider(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        pointer: Option<PointPx>,
        scale: f64,
    ) -> Result<Option<WidgetEvent>, WidgetError> {
        let Some((id, ControlKind::Slider(slider))) = self.enabled(node) else {
            return Ok(None);
        };
        let (Some(point), Some(bounds)) = (pointer, scene.widget_bounds(node)) else {
            return Ok(None);
        };
        let axis = pixel::slider_axis(bounds, scale, self.theme.padding);
        self.emit(
            scene,
            id,
            ControlAction::SetValue(slider_value_at(slider, axis, point.x)),
        )
    }

    fn emit(
        &mut self,
        scene: &mut Scene,
        id: ControlId,
        action: ControlAction,
    ) -> Result<Option<WidgetEvent>, WidgetError> {
        // Managed aliases do not outlive the original control's scene node.
        // Direct callers of `perform` still get a validation error.
        if self
            .control_node(id)
            .is_some_and(|node| !scene.contains_node(node))
        {
            return Ok(None);
        }
        let event = self.perform(scene, id, action)?;
        Ok((event.change != ControlChange::Unchanged).then_some(event))
    }

    fn check_label(text: &str) -> Result<(), WidgetError> {
        if text.len() > MAX_LABEL_BYTES || text.chars().any(char::is_control) {
            Err(WidgetError::InvalidLabel)
        } else {
            Ok(())
        }
    }
}

fn slider_value_at(slider: SteppedValue, bounds: RectPx, x: i32) -> i32 {
    let width = i64::from(bounds.right) - i64::from(bounds.left) - 1;
    if width <= 0 {
        return slider.min;
    }
    let position = (i64::from(x) - i64::from(bounds.left)).clamp(0, width);
    let steps = (i64::from(slider.max) - i64::from(slider.min)) / i64::from(slider.step);
    let numerator = position as u64 * steps as u64;
    let width = width as u64;
    let index = numerator / width + u64::from(numerator % width * 2 >= width);
    (i64::from(slider.min) + index as i64 * i64::from(slider.step)) as i32
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod composite_tests;

#[cfg(test)]
mod pixel_tests;
