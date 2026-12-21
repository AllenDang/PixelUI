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
mod appearance;
use appearance::color;
pub use appearance::{Image, Skin, Theme};
pub mod components;
mod control_input;
mod dispatch;
mod list;
pub use list::{List, ListSelectionMode, RowIndex};
mod message;
pub use message::WidgetMessage;
mod overlay_lifecycle;
pub use overlay_lifecycle::OverlayKind;
mod pixel_canvas;
pub use pixel_canvas::{CanvasView, PixelCanvas, Texel};
pub use scroll::ScrollView;
mod dropdown;
pub use dropdown::DropdownSpec;
mod grid;
pub use grid::{GridItem, VirtualGrid};
mod icon;
pub use icon::{BUILTIN_ICONS, Icon, IconStyle};
mod label;
pub use label::{LabelAlign, LabelFormat, LabelIcon, LabelLayout, LabelOverflow, TextRole};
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
pub use outline_view::{OutlineUpdateError, OutlineView};
mod overlay;
pub use overlay::{DialogOutcome, OverlayPlacement};
mod pages;
pub use pages::{PageAction, PageChange, PageDeck, PageId, PageMode, PageSpec};
mod paint;
pub(crate) use paint::TextPainter;
mod picker;
mod pixel;
#[cfg(feature = "text-widgets")]
pub use picker::{
    AssetItem, AssetSpec, CivilLimits, FontValue, NumberInputSpec, SymbolItem, TreePickerMode,
    TreePickerSpec,
};
pub use picker::{
    CivilPeriod, DateSpan, GradientStop, Picker, PickerChange, PickerSpec, PickerValue,
    RangeSliderSpec, sample_gradient,
};
mod row_selection;
mod scroll;
#[cfg(feature = "accessibility")]
mod virtual_ids;
pub use scroll::{ScrollAxis, ScrollOffsetPx, ScrollPort, ScrollSizePx, ScrollThumbPx};
mod scroll_area;
pub use scroll_area::ScrollArea;
mod splitter;
pub use splitter::Splitter;
mod table;
pub use table::{
    ColumnKey, RowKey, SortDirection, TableColumn, TableError, TableModel, TableOrdering, TableRow,
    TableSort,
};
mod table_view;
pub use table_view::{TableUpdateError, TableView};
mod text_backend;
#[cfg(feature = "text-widgets")]
mod text_field;
#[cfg(feature = "text-widgets")]
pub use text_field::TextField;
#[cfg(feature = "text-widgets")]
pub(crate) use text_field::TextMotion;
#[cfg(feature = "text-widgets")]
mod select;
#[cfg(feature = "text-widgets")]
pub use select::{PaletteCommand, SelectListSpec, SelectOption, SelectSpec};
#[cfg(feature = "text-widgets")]
mod combo;
#[cfg(feature = "text-widgets")]
pub use combo::{ComboMode, ComboSpec, ComboValue};
mod toolbar;
pub use toolbar::{ToolbarItem, ToolbarSpec};
#[cfg(feature = "time-zones")]
mod time_zone;
#[cfg(feature = "time-zones")]
pub use time_zone::{LocalTimeResolution, resolve_local_time, time_zone_data_version};
mod tooltip;

/// Maximum UTF-8 byte length of a widget label or display row. This is not
/// a text document limit. Validate or derive a display title before publishing
/// an unbounded draft, so rejection need not discard the user's text.
pub const MAX_LABEL_BYTES: usize = 4096;

mod custom;
pub use custom::{
    CustomAccessibility, CustomAction, CustomEvent, CustomInput, CustomPaint, CustomResponse,
    CustomRole, CustomWidget,
};
mod managed;
mod model;
mod page_bindings;
mod properties;
pub use managed::ControlHandle;
pub use model::{GroupKind, Progress, StatusKind, Widget, WidgetError, WidgetEvent};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PointerPress {
    node: NodeId,
    step: Option<StepDirection>,
    capture_version: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct KeyPress {
    key: Key,
    node: NodeId,
    focus_version: u64,
}

pub struct Widgets {
    registry_id: u64,
    theme: Theme,
    by_node: NodeMap<Widget>,
    custom: custom::CustomWidgets,
    label_formats: Metadata<NodeId, LabelFormat>,
    icons: Metadata<NodeId, IconStyle>,
    item_icons: Metadata<NodeId, Metadata<RowKey, IconStyle>>,
    text_roles: Metadata<NodeId, TextRole>,
    dropdowns: Metadata<ControlId, dropdown::Dropdown>,
    pickers: Metadata<NodeId, picker::Mounted>,
    picker_parts: Metadata<NodeId, (NodeId, picker::Part)>,
    picker_aliases: Metadata<NodeId, NodeId>,
    picker_groups: Metadata<crate::controls::RadioGroup, ()>,
    next_picker_id: Option<u32>,
    dropdown_scale: f64,
    scroll_areas: Vec<NodeId>,
    layout_bindings_dirty: bool,
    outer_writers: managed::OuterWriters,
    // One node per successful control registration, in its dense slot order.
    control_nodes: Vec<NodeId>,
    controls: Controls,
    hovered_control: Option<NodeId>,
    pressed: Option<PointerPress>,
    key_press: Option<KeyPress>,
    list_press: Option<list::ListPress>,
    composite_capture: Option<(NodeId, u64)>,
    canvas_drag: Option<NodeId>,
    tab_pages: Metadata<crate::controls::RadioGroup, PageDeck>,
    disclosures: Metadata<ControlId, components::disclosure::DisclosureBinding>,
    #[cfg(feature = "text-widgets")]
    text_action_guards: Metadata<NodeId, Vec<ControlId>>,
    #[cfg(feature = "text-widgets")]
    selects: Metadata<NodeId, select::Select>,
    #[cfg(feature = "text-widgets")]
    select_parts: Metadata<NodeId, (NodeId, select::Part)>,
    #[cfg(feature = "text-widgets")]
    combos: Metadata<NodeId, combo::Combo>,
    #[cfg(feature = "text-widgets")]
    combo_lists: Metadata<NodeId, NodeId>,
    #[cfg(feature = "text-widgets")]
    active_combo: Option<NodeId>,
    overlay: Option<NodeId>,
    overlay_layouts: Metadata<NodeId, overlay::OverlayLayout>,
    dialog_buttons: Metadata<NodeId, (NodeId, DialogOutcome)>,
    command_items: Metadata<ControlId, Vec<NodeId>>,
    menu_buttons: Metadata<NodeId, NodeId>,
    menu_bars: Vec<Vec<NodeId>>,
    menu_bar_hover: Option<NodeId>,
    context_menus: Metadata<NodeId, NodeId>,
    menu_parents: Vec<menu::MenuParent>,
    menu_point: Option<PointPx>,
    shortcuts: Metadata<crate::input::Shortcut, ControlId>,
    active_recorder: Option<(NodeId, u64)>,
    toolbars: Vec<toolbar::Toolbar>,
    tooltips: Metadata<NodeId, tooltip::Tooltip>,
    help: tooltip::HoverHelp,
    toasts: components::toast::Toasts,
    spinner_nodes: Vec<NodeId>,
    spinner_step: u8,
    spinner_due: Option<std::time::Instant>,
    #[cfg(feature = "accessibility")]
    accessible_names: Metadata<NodeId, String>,
    #[cfg(feature = "accessibility")]
    accessible_identities: a11y::AccessibleIdentities,
}

impl Widgets {
    pub fn new(theme: Theme) -> Result<Self, WidgetError> {
        if !(1..=256).contains(&theme.font_size) {
            return Err(WidgetError::InvalidTheme);
        }
        Ok(Self {
            registry_id: managed::next_registry_id()?,
            theme,
            by_node: NodeMap::new(),
            custom: custom::CustomWidgets::default(),
            label_formats: Metadata::new(),
            icons: Metadata::new(),
            item_icons: Metadata::new(),
            text_roles: Metadata::new(),
            dropdowns: Metadata::new(),
            pickers: Metadata::new(),
            picker_parts: Metadata::new(),
            picker_aliases: Metadata::new(),
            picker_groups: Metadata::new(),
            next_picker_id: Some(u32::MAX),
            dropdown_scale: 1.,
            scroll_areas: Vec::new(),
            layout_bindings_dirty: false,
            outer_writers: managed::OuterWriters::default(),
            control_nodes: Vec::new(),
            controls: Controls::default(),
            hovered_control: None,
            pressed: None,
            key_press: None,
            list_press: None,
            composite_capture: None,
            canvas_drag: None,
            tab_pages: Metadata::new(),
            disclosures: Metadata::new(),
            #[cfg(feature = "text-widgets")]
            text_action_guards: Metadata::new(),
            #[cfg(feature = "text-widgets")]
            selects: Metadata::new(),
            #[cfg(feature = "text-widgets")]
            select_parts: Metadata::new(),
            #[cfg(feature = "text-widgets")]
            combos: Metadata::new(),
            #[cfg(feature = "text-widgets")]
            combo_lists: Metadata::new(),
            #[cfg(feature = "text-widgets")]
            active_combo: None,
            overlay: None,
            overlay_layouts: Metadata::new(),
            dialog_buttons: Metadata::new(),
            command_items: Metadata::new(),
            menu_buttons: Metadata::new(),
            menu_bars: Vec::new(),
            menu_bar_hover: None,
            context_menus: Metadata::new(),
            menu_parents: Vec::new(),
            menu_point: None,
            shortcuts: Metadata::new(),
            active_recorder: None,
            toolbars: Vec::new(),
            tooltips: Metadata::new(),
            help: tooltip::HoverHelp::default(),
            toasts: components::toast::Toasts::default(),
            spinner_nodes: Vec::new(),
            spinner_step: 0,
            spinner_due: None,
            #[cfg(feature = "accessibility")]
            accessible_names: Metadata::new(),
            #[cfg(feature = "accessibility")]
            accessible_identities: a11y::AccessibleIdentities::default(),
        })
    }

    /// Low-level binding. For ordinary interactive widgets prefer
    /// [`Self::bind_managed`]; this path allows deliberate one-modality nodes.
    pub fn bind(&mut self, scene: &Scene, node: NodeId, widget: Widget) -> Result<(), WidgetError> {
        if scene.widget_bounds(node).is_none() {
            return Err(WidgetError::UnknownNode { node });
        }
        if let Widget::Control { spec, .. } = &widget
            && let Some((group, _)) = spec.kind.choice()
            && (self.tab_pages.contains_key(&group) || self.picker_groups.contains_key(&group))
        {
            return Err(WidgetError::InvalidPages);
        }
        if matches!(widget, Widget::Overlay(_) | Widget::Tooltip { .. })
            && self.bound_visibility_owns(node)
        {
            return Err(WidgetError::InvalidPages);
        }
        if self.by_node.contains_key(&node) || self.custom.contains_key(&node) {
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
                self.layout_bindings_dirty = true;
            }
            Widget::Splitter(split) => {
                if split.divider.is_some_and(|expected| expected != node)
                    || !scene.widget_spec(node).is_some_and(|spec| {
                        spec.parent == Some(split.container) && spec.focusable && spec.hit_testable
                    })
                {
                    return Err(WidgetError::InvalidSplitter { node });
                }
                self.layout_bindings_dirty = true;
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
    /// The event is returned to this caller, not replayed to a runner callback.
    /// `id` is local to this registry. For a retained cross-callback reference
    /// use [`Self::control_handle`] and [`Self::perform_handle`].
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
        self.apply_bound_visibility(scene, id, action)?;
        let change = self.controls.apply(id, action)?;
        if change != ControlChange::Unchanged {
            self.sync_control_spec(node, id);
        }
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
                .is_some_and(|press| !self.accepts_input_owner(scene, press.node))
            {
                self.set_key_press(scene, None);
            }
            if self
                .hovered_control
                .is_some_and(|node| self.enabled(node).is_none())
            {
                self.set_hovered_control(scene, None);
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
            self.sync_control_spec(previous_node, previous);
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

    /// Clears a radio, tab or segment group and repaints its previous choice.
    /// Returns `None` without changing focus, visibility or controls if there is
    /// no choice or its bound node does not belong to the supplied live scene.
    pub fn clear_choice(
        &mut self,
        scene: &mut Scene,
        group: crate::controls::RadioGroup,
    ) -> Option<ControlId> {
        if self.tab_pages.contains_key(&group) {
            return None;
        }
        let id = self.controls.choice(group)?;
        let node = self
            .control_node(id)
            .filter(|&node| scene.contains_node(node))?;
        self.controls.clear_choice(group);
        self.sync_control_spec(node, id);
        scene.invalidate_content(node);
        self.invalidate_command_items(scene, id);
        Some(id)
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
        if !scene.contains_node(node) || !self.toast_button_allowed(scene, node) {
            return false;
        }
        #[cfg(feature = "text-widgets")]
        if self.suggestion_composition_active(node)
            || self.picker_plane_composing(scene, node)
            || self.asset_grid_composing(node)
            || self.tree_result_composing(node)
            || self.symbol_trigger_blocked(scene, node)
        {
            return false;
        }
        match self.by_node.get(&node) {
            Some(Widget::Control { id, .. } | Widget::CommandItem { id }) => {
                #[cfg(feature = "text-widgets")]
                if self.text_action_deferred(scene, *id) {
                    return false;
                }
                if !self.bound_visibility_live(scene, *id) {
                    return false;
                }
                self.controls.state(*id).is_some_and(|state| state.enabled)
                    && self
                        .control_node(*id)
                        .is_some_and(|source| scene.contains_node(source))
            }
            _ => true,
        }
    }

    pub(crate) fn verify_nodes(&self, scene: &Scene) -> Result<(), WidgetError> {
        for &node in self.by_node.keys().chain(self.custom.keys()) {
            if scene.widget_bounds(node).is_none() {
                return Err(WidgetError::UnknownNode { node });
            }
        }
        self.verify_visibility_endpoints(scene)
    }

    fn check_label(text: &str) -> Result<(), WidgetError> {
        if text.len() > MAX_LABEL_BYTES || text.chars().any(char::is_control) {
            Err(WidgetError::InvalidLabel)
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod composite_tests;

#[cfg(test)]
mod pixel_tests;
