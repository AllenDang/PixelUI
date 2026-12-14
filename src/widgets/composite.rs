use super::*;
use crate::{
    raster::Canvas,
    scene::{FocusDirection, SceneError},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayKind {
    Dialog,
    Alert,
    Sheet,
    Popup,
    Menu,
}

/// Source row index, which remains stable when a keyed list is reordered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RowIndex(pub usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Texel {
    pub x: u32,
    pub y: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WidgetMessage {
    Control(WidgetEvent),
    ListSelected {
        node: NodeId,
        row: RowIndex,
    },
    ListSelectionChanged {
        node: NodeId,
        row: RowIndex,
        selected: bool,
    },
    ListReordered {
        node: NodeId,
        row: super::RowKey,
        before: Option<super::RowKey>,
    },
    ListActivated {
        node: NodeId,
        row: RowIndex,
    },
    TableSelected {
        node: NodeId,
        row: super::RowKey,
    },
    TableSorted {
        node: NodeId,
        sort: super::TableSort,
    },
    GridSelected {
        node: NodeId,
        key: super::RowKey,
    },
    OutlineChanged {
        node: NodeId,
        change: super::OutlineChange,
    },
    SplitChanged {
        node: NodeId,
        leading_basis_points: u16,
    },
    CanvasPicked {
        node: NodeId,
        texel: Texel,
    },
    OverlayDismissed {
        node: NodeId,
        kind: OverlayKind,
    },
    DialogResolved {
        node: NodeId,
        outcome: DialogOutcome,
    },
    #[cfg(feature = "text-widgets")]
    TextChanged {
        node: NodeId,
        revision: crate::text::Revision,
    },
    #[cfg(feature = "text-widgets")]
    SearchSubmitted {
        node: NodeId,
    },
}

/// An independently usable vertical scroll model. Coordinates are physical pixels.
#[derive(Default)]
pub struct ScrollView {
    offset: u64,
}

impl ScrollView {
    pub fn offset(&self, content: u64, viewport: u32) -> u64 {
        self.offset.min(content.saturating_sub(u64::from(viewport)))
    }

    pub fn scroll(&mut self, delta_px: i64, content: u64, viewport: u32) -> bool {
        let old = self.offset(content, viewport);
        self.offset = old
            .saturating_add_signed(delta_px)
            .min(content.saturating_sub(u64::from(viewport)));
        self.offset != old
    }

    pub(super) fn consume_wheel(&mut self, delta: i32, content: u64, viewport: u32) -> i32 {
        let old = self.offset(content, viewport);
        self.scroll(i64::from(delta), content, viewport);
        // Clamping only reduces movement, so the remainder fits the original i32 delta.
        (i128::from(delta) + i128::from(old) - i128::from(self.offset)) as i32
    }

    /// Place a content-local child in window coordinates. Parent it to the viewport
    /// node to share scene clipping and hit testing. Units are physical pixels.
    pub fn place_child(&self, viewport: RectPx, content_height: u64, child: RectPx) -> RectPx {
        super::ScrollOffsetPx {
            x: 0,
            y: self.offset(content_height, viewport.bottom.abs_diff(viewport.top)),
        }
        .place_child(viewport, child)
    }

    pub(super) fn reveal(&mut self, start: u64, end: u64, content: u64, viewport: u32) {
        let old = self.offset(content, viewport);
        let viewport_end = old + u64::from(viewport);
        let next = if start < old || end - start > u64::from(viewport) {
            start
        } else if end > viewport_end {
            end - u64::from(viewport)
        } else {
            old
        };
        self.offset = next.min(content.saturating_sub(u64::from(viewport)));
    }

    pub(super) fn set_offset(&mut self, offset: u64, content: u64, viewport: u32) -> bool {
        let old = self.offset(content, viewport);
        self.offset = offset.min(content.saturating_sub(u64::from(viewport)));
        self.offset != old
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ListSelectionMode {
    #[default]
    Single,
    Multiple,
}

pub(super) struct ListRows {
    pub(super) range: std::ops::Range<u64>,
    height: u32,
    offset: u64,
}

impl ListRows {
    pub(super) fn rect(&self, bounds: RectPx, index: u64) -> RectPx {
        super::scroll::virtual_row_rect(bounds, index, self.height, self.offset)
    }
}

pub struct List {
    pub(super) labels: Vec<String>,
    pub(super) selected: Option<RowIndex>,
    multiple: Option<super::row_selection::RowSelection>,
    directory: Option<Box<super::list_rows::ListDirectory>>,
    pub(super) scroll: ScrollView,
    #[cfg(feature = "text-widgets")]
    pub(super) search: Option<NodeId>,
    row_height: u16,
}

impl List {
    pub fn new(row_height_logical: u16, labels: Vec<String>) -> Result<Self, WidgetError> {
        if !(1..=512).contains(&row_height_logical) || labels.len() > u32::MAX as usize {
            return Err(WidgetError::InvalidList);
        }
        for label in &labels {
            Widgets::check_label(label)?;
        }
        Ok(Self {
            labels,
            selected: None,
            multiple: None,
            directory: None,
            scroll: ScrollView::default(),
            #[cfg(feature = "text-widgets")]
            search: None,
            row_height: row_height_logical,
        })
    }

    /// Creates a sectioned list with declared stable keys and an initial display order.
    pub fn from_rows(
        row_height_logical: u16,
        rows: Vec<super::ListRow>,
    ) -> Result<Self, WidgetError> {
        let (directory, labels) = super::list_rows::ListDirectory::new(rows)?;
        let mut list = Self::new(row_height_logical, labels)?;
        list.directory = Some(Box::new(directory));
        Ok(list)
    }

    pub(super) fn source_at(&self, display: usize) -> Option<RowIndex> {
        match &self.directory {
            Some(order) => order.source_at(display),
            None => (display < self.labels.len()).then_some(RowIndex(display)),
        }
    }

    pub(super) fn display_of(&self, row: RowIndex) -> Option<usize> {
        match &self.directory {
            Some(order) => order.display_of(row),
            None => (row.0 < self.labels.len()).then_some(row.0),
        }
    }

    pub(super) fn is_section(&self, row: RowIndex) -> bool {
        self.directory.as_ref().and_then(|order| order.kind(row))
            == Some(super::ListRowKind::Section)
    }

    pub(super) fn next_item(&self, up: bool) -> Option<RowIndex> {
        let current = self.selected.and_then(|row| self.display_of(row));
        let item = |index| self.source_at(index).filter(|&row| !self.is_section(row));
        if up {
            (0..current.unwrap_or(self.labels.len()))
                .rev()
                .find_map(item)
        } else {
            let first = current.map_or(0, |index| index + 1);
            (first..self.labels.len()).find_map(item)
        }
        .or(self.selected)
    }

    /// In multiple mode clicks and Space toggle rows; arrows move the cursor
    /// without clearing other selections. Enter activates the cursor row.
    pub fn with_selection_mode(mut self, mode: ListSelectionMode) -> Self {
        self.multiple = (mode == ListSelectionMode::Multiple).then(Default::default);
        self
    }

    pub(super) fn is_multiple(&self) -> bool {
        self.multiple.is_some()
    }

    pub(super) fn is_selected(&self, row: RowIndex) -> bool {
        self.multiple
            .as_ref()
            .map_or(self.selected == Some(row), |set| set.contains(row.0))
    }

    pub(super) fn toggle_row(&mut self, node: NodeId, row: RowIndex) -> Option<WidgetMessage> {
        let set = self.multiple.as_mut()?;
        self.selected = Some(row);
        let selected = set.toggle(row.0);
        Some(WidgetMessage::ListSelectionChanged {
            node,
            row,
            selected,
        })
    }

    pub(super) fn dimensions(&self, bounds: RectPx, scale: f64) -> (u64, u64, u32) {
        let row = (f64::from(self.row_height) * scale)
            .round()
            .clamp(1., f64::from(i32::MAX)) as u64;
        (
            row,
            row * self.labels.len() as u64,
            bounds.bottom.abs_diff(bounds.top),
        )
    }

    pub(super) fn visible_rows(&self, bounds: RectPx, clip: RectPx, scale: f64) -> ListRows {
        let (height, content, viewport) = self.dimensions(bounds, scale);
        let height = height as u32;
        let offset = self.scroll.offset(content, viewport);
        let mut range =
            super::scroll::clipped_tracks(bounds.top, clip.top..clip.bottom, offset, height);
        range.end = range.end.min(self.labels.len() as u64);
        ListRows {
            range,
            height,
            offset,
        }
    }

    fn row_at(&self, position: PointPx, bounds: RectPx, scale: f64) -> Option<RowIndex> {
        if !bounds.contains(position) {
            return None;
        }
        let (height, content, viewport) = self.dimensions(bounds, scale);
        let index = (u64::from(position.y.abs_diff(bounds.top))
            + self.scroll.offset(content, viewport))
            / height;
        self.source_at(usize::try_from(index).ok()?)
            .filter(|&row| !self.is_section(row))
    }
}

impl Widgets {
    pub fn list_row_key(&self, node: NodeId, row: RowIndex) -> Option<super::RowKey> {
        let Widget::List(list) = self.by_node.get(&node)? else {
            return None;
        };
        match &list.directory {
            Some(order) => order.key(row),
            None => list
                .display_of(row)
                .map(|index| super::RowKey(index as u64)),
        }
    }

    /// Moves a keyed item before another row (`None` appends). Headers are anchors
    /// and cannot themselves move through this item action. Cell/selection identity
    /// is unaffected; a move can transfer an item between sections.
    pub fn move_list_row(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        row: super::RowKey,
        before: Option<super::RowKey>,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        if scene.widget_bounds(node).is_none() {
            return Err(WidgetError::UnknownNode { node });
        }
        let Some(Widget::List(list)) = self.by_node.get_mut(&node) else {
            return Err(WidgetError::InvalidList);
        };
        if !list
            .directory
            .as_mut()
            .ok_or(WidgetError::InvalidList)?
            .move_before(row, before)?
        {
            return Ok(None);
        }
        self.list_press = self.list_press.filter(|&(list, _)| list != node);
        scene.invalidate_content(node);
        Ok(Some(WidgetMessage::ListReordered { node, row, before }))
    }

    /// Reads selected source rows in ascending display order. The cursor in a multiple
    /// list does not imply that its row is selected.
    pub fn list_selection(&self, node: NodeId) -> Option<Vec<RowIndex>> {
        let Widget::List(list) = self.by_node.get(&node)? else {
            return None;
        };
        let rows = match &list.multiple {
            Some(rows) => match &list.directory {
                None => rows.iter().map(RowIndex).collect(),
                Some(order) => {
                    // Project once per selected row. Sorting scalar display
                    // indices avoids redoing the directory lookup in each comparison.
                    let mut display: Vec<_> = rows
                        .iter()
                        .map(|row| order.display_of(RowIndex(row)))
                        .collect::<Option<_>>()?;
                    display.sort_unstable();
                    display
                        .into_iter()
                        .map(|index| order.source_at(index))
                        .collect::<Option<_>>()?
                }
            },
            None => list.selected.into_iter().collect(),
        };
        Some(rows)
    }
}

pub struct PixelCanvas {
    image: Image,
    zoom: u8,
    origin: PointPx,
    centered: bool,
    drag: Option<(PointPx, bool)>,
}

impl PixelCanvas {
    /// The image origin is relative to the viewport. Zoom is physical pixels per texel.
    pub fn new(image: Image, zoom: u8, origin: PointPx) -> Result<Self, WidgetError> {
        if !(1..=64).contains(&zoom) {
            return Err(WidgetError::InvalidZoom);
        }
        Ok(Self {
            image,
            zoom,
            origin,
            centered: false,
            drag: None,
        })
    }

    /// Start at the viewport center; panning is an offset from that center.
    /// Zoom still uses an integer number of physical pixels per texel.
    pub fn centered(image: Image, zoom: u8) -> Result<Self, WidgetError> {
        let mut canvas = Self::new(image, zoom, PointPx { x: 0, y: 0 })?;
        canvas.centered = true;
        Ok(canvas)
    }

    pub fn hit_texel(&self, viewport: RectPx, pointer: PointPx) -> Option<Texel> {
        if !viewport.contains(pointer) {
            return None;
        }
        let (x, y) = self.screen_origin(viewport);
        let x = (i64::from(pointer.x) - x).div_euclid(i64::from(self.zoom));
        let y = (i64::from(pointer.y) - y).div_euclid(i64::from(self.zoom));
        (x >= 0
            && x < i64::from(self.image.extent.width)
            && y >= 0
            && y < i64::from(self.image.extent.height))
        .then_some(Texel {
            x: x as u32,
            y: y as u32,
        })
    }

    fn screen_origin(&self, viewport: RectPx) -> (i64, i64) {
        let (x, y) = self.center_offset(viewport, self.zoom);
        (
            i64::from(viewport.left) + i64::from(self.origin.x) + x,
            i64::from(viewport.top) + i64::from(self.origin.y) + y,
        )
    }

    fn center_offset(&self, viewport: RectPx, zoom: u8) -> (i64, i64) {
        if !self.centered {
            return (0, 0);
        }
        (
            (i64::from(viewport.right.abs_diff(viewport.left))
                - i64::from(self.image.extent.width) * i64::from(zoom))
            .div_euclid(2),
            (i64::from(viewport.bottom.abs_diff(viewport.top))
                - i64::from(self.image.extent.height) * i64::from(zoom))
            .div_euclid(2),
        )
    }

    fn pan(&mut self, x: i64, y: i64) -> bool {
        let old = self.origin;
        self.origin = PointPx {
            x: edge(i64::from(old.x) + x),
            y: edge(i64::from(old.y) + y),
        };
        old != self.origin
    }

    fn zoom_at(&mut self, viewport: RectPx, point: PointPx, increase: bool) -> bool {
        let old = self.zoom;
        let next = if increase {
            old.saturating_mul(2).min(64)
        } else {
            (old / 2).max(1)
        };
        if old == next {
            return false;
        }
        let (x, y) = self.screen_origin(viewport);
        let relative_x = i64::from(point.x) - x;
        let relative_y = i64::from(point.y) - y;
        let transform =
            |relative: i64| relative - (relative * i64::from(next)).div_euclid(i64::from(old));
        let old_center = self.center_offset(viewport, old);
        let new_center = self.center_offset(viewport, next);
        self.pan(
            transform(relative_x) + old_center.0 - new_center.0,
            transform(relative_y) + old_center.1 - new_center.1,
        );
        self.zoom = next;
        true
    }

    pub(super) fn paint(
        &self,
        canvas: &mut Canvas<'_>,
        viewport: RectPx,
        clip: RectPx,
        checker: [Rgba; 2],
    ) {
        let (x, y) = self.screen_origin(viewport);
        canvas.blit_integer_over_checker(
            &self.image.pixmap().expect("validated Image"),
            (x, y),
            self.zoom,
            clip,
            checker,
        );
    }
}

pub(super) fn edge(value: i64) -> i32 {
    value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

impl Widgets {
    /// The overlay node (inserted last) and its children are retained scene nodes. Configure
    /// the root initially hidden. Opening acquires a focus scope; closing restores live focus.
    pub fn open_overlay(&mut self, scene: &mut Scene, node: NodeId) -> Result<(), WidgetError> {
        if !matches!(self.by_node.get(&node), Some(Widget::Overlay(_))) {
            return Err(WidgetError::NotOverlay { node });
        }
        if scene.modal_root() == Some(node) {
            return Ok(());
        }
        if scene.modal_root().is_some() {
            return Err(WidgetError::OverlayBusy);
        }
        if !self.place_overlay(scene, node, self.dropdown_scale)? {
            return Ok(());
        }
        scene.set_visible(node, true)?;
        if let Err(error) = scene.set_modal(Some(node)) {
            scene.set_visible(node, false)?;
            return Err(error.into());
        }
        self.refresh_modal_restore(scene);
        self.overlay = Some(node);
        self.hide_tooltip(scene);
        self.cancel_drag();
        self.set_pressed(scene, None);
        self.set_key_press(scene, None);
        if scene
            .focus()
            .is_none_or(|focus| !self.accepts_input_owner(scene, focus))
        {
            scene.step_focus_filtered(FocusDirection::Forward, |scene, node| {
                self.accepts_input_owner(scene, node)
            });
        }
        self.dialog_cancel_focus(scene, node);
        Ok(())
    }

    pub fn close_overlay(&mut self, scene: &mut Scene, node: NodeId) -> Result<(), WidgetError> {
        if !matches!(self.by_node.get(&node), Some(Widget::Overlay(_))) {
            return Err(WidgetError::NotOverlay { node });
        }
        if self.overlay == Some(node) || self.menu_parents.iter().any(|parent| parent.root == node)
        {
            if let Some(active) = self.overlay.take() {
                self.refresh_modal_restore(scene);
                scene.set_modal(None)?;
                let _ = scene.set_visible(active, false);
            }
            for parent in self.menu_parents.drain(..) {
                let _ = scene.set_visible(parent.root, false);
            }
            self.menu_point = None;
        }
        scene.set_visible(node, false)?;
        self.set_pressed(scene, None);
        self.set_key_press(scene, None);
        Ok(())
    }

    /// Updates pan/zoom through the same retained damage path as physical input.
    pub fn position_canvas(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        zoom: u8,
        origin: PointPx,
    ) -> Result<bool, WidgetError> {
        if !(1..=64).contains(&zoom) {
            return Err(WidgetError::InvalidZoom);
        }
        if scene.widget_bounds(node).is_none() {
            return Err(WidgetError::UnknownNode { node });
        }
        let Some(Widget::PixelCanvas(canvas)) = self.by_node.get_mut(&node) else {
            return Err(WidgetError::NotCanvas { node });
        };
        if !canvas.centered && canvas.zoom == zoom && canvas.origin == origin {
            return Ok(false);
        }
        canvas.zoom = zoom;
        canvas.origin = origin;
        canvas.centered = false;
        scene.invalidate_content(node);
        Ok(true)
    }

    pub(crate) fn reconcile_overlay(&mut self, scene: &mut Scene) {
        if let Some(node) = self.overlay
            && scene.modal_root() != Some(node)
        {
            self.overlay = None;
            let _ = scene.set_visible(node, false);
            for parent in self.menu_parents.drain(..) {
                let _ = scene.set_visible(parent.root, false);
            }
            self.menu_point = None;
            self.set_pressed(scene, None);
            self.set_key_press(scene, None);
        }
    }

    pub(crate) fn dispatch(
        &mut self,
        scene: &mut Scene,
        event: Input,
        route: Routing,
        pointer: Option<PointPx>,
        scale: f64,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        self.reconcile_overlay(scene);
        if !self.tooltips.is_empty() {
            self.tooltip_input(scene, event, route.target, std::time::Instant::now());
        }
        if self.context_input(scene, event, route.target, pointer)? {
            return Ok(None);
        }
        if let Input::Key {
            key: Key::Command(shortcut),
            phase: Phase::Pressed,
        } = event
        {
            self.set_key_press(scene, None);
            return self
                .shortcut_event(scene, shortcut)?
                .map(|event| self.control_message(scene, event))
                .transpose();
        }
        if route.focus_changed {
            self.set_key_press(scene, None);
        }
        // Gesture owners are cleared on blur, removal, capture steals and modal transitions.
        if let Some(node) = self.canvas_drag
            && scene.capture_owner() != Some(node)
            && route.released_capture != Some(node)
        {
            self.cancel_drag();
        }
        if matches!(event, Input::WindowFocused { focused: false }) {
            self.cancel_drag();
        }
        let primary_release = matches!(
            event,
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Released
            }
        );
        let released_list = if primary_release {
            self.list_press.take()
        } else {
            if self
                .list_press
                .is_some_and(|(node, _)| scene.capture_owner() != Some(node))
            {
                self.list_press = None;
            }
            None
        };
        if let Some(node) = scene.modal_root()
            && let Some(Widget::Overlay(kind)) = self.by_node.get(&node)
        {
            let kind = *kind;
            let escape = matches!(
                event,
                Input::Key {
                    key: Key::Escape,
                    phase: Phase::Pressed
                }
            );
            let outside = matches!(kind, OverlayKind::Popup | OverlayKind::Menu)
                && route.target.is_none()
                && pointer.is_some_and(|p| {
                    scene
                        .widget_clip(node)
                        .is_some_and(|rect| !rect.contains(p))
                })
                && matches!(
                    event,
                    Input::PointerButton {
                        button: PointerButton::Primary,
                        phase: Phase::Pressed
                    }
                );
            if kind == OverlayKind::Menu {
                let back = escape
                    || matches!(
                        event,
                        Input::Key {
                            key: Key::Left,
                            phase: Phase::Pressed
                        }
                    );
                if back && self.menu_back(scene, node)? {
                    return Ok(None);
                }
                if matches!(
                    event,
                    Input::Key {
                        key: Key::Right,
                        phase: Phase::Pressed
                    }
                ) && let Some(trigger) = route.target
                    && self.menu_button(scene, trigger)?
                {
                    return Ok(None);
                }
                if matches!(
                    event,
                    Input::Key {
                        key: Key::Left | Key::Right,
                        phase: Phase::Pressed
                    }
                ) {
                    return Ok(None);
                }
            }
            if escape || outside {
                self.close_overlay(scene, node)?;
                return Ok(Some(
                    if matches!(
                        kind,
                        OverlayKind::Dialog | OverlayKind::Alert | OverlayKind::Sheet
                    ) && self.overlay_layouts.contains_key(&node)
                    {
                        WidgetMessage::DialogResolved {
                            node,
                            outcome: DialogOutcome::Dismissed,
                        }
                    } else {
                        WidgetMessage::OverlayDismissed { node, kind }
                    },
                ));
            }
            if kind == OverlayKind::Menu
                && let Input::Key {
                    key: Key::Up | Key::Down,
                    phase: Phase::Pressed,
                } = event
            {
                self.set_key_press(scene, None);
                let direction = if matches!(event, Input::Key { key: Key::Up, .. }) {
                    FocusDirection::Backward
                } else {
                    FocusDirection::Forward
                };
                scene.step_focus_filtered(direction, |scene, node| {
                    self.accepts_input_owner(scene, node)
                });
                return Ok(None);
            }
            if matches!(
                kind,
                OverlayKind::Menu
                    | OverlayKind::Dialog
                    | OverlayKind::Alert
                    | OverlayKind::Sheet
                    | OverlayKind::Popup
            ) && let Input::Key {
                key: Key::Tab(direction),
                phase: Phase::Pressed,
            } = event
                && scene
                    .focus()
                    .is_some_and(|node| !self.accepts_input_owner(scene, node))
            {
                scene.step_focus_filtered(direction, |scene, node| {
                    self.accepts_input_owner(scene, node)
                });
                return Ok(None);
            }
        }
        #[cfg(feature = "text-widgets")]
        if let (
            Input::Key {
                key,
                phase: Phase::Pressed,
            },
            Some(node),
        ) = (event, route.target)
            && self.search_suggestion_key(scene, node, key, scale)
        {
            return Ok(None);
        }
        if let Some(node) = route.target
            && let Some(bounds) = scene.widget_bounds(node)
        {
            let hit = if matches!(event, Input::PointerButton { .. } | Input::Scroll { .. })
                && matches!(
                    self.by_node.get(&node),
                    Some(
                        Widget::List(_)
                            | Widget::PixelCanvas(_)
                            | Widget::Table(_)
                            | Widget::Outline(_)
                            | Widget::VirtualGrid(_)
                    )
                ) {
                pointer.filter(|&p| scene.hit_test(p) == Some(node))
            } else {
                None
            };
            if let Input::Scroll {
                delta_x_px,
                delta_y_px,
            } = event
                && !matches!(self.by_node.get(&node), Some(Widget::PixelCanvas(_)))
            {
                self.scroll_ancestor(scene, node, scale, delta_x_px, delta_y_px);
                return Ok(None);
            }
            match self.by_node.get_mut(&node) {
                Some(Widget::List(list)) => {
                    let (row_height, content, viewport) = list.dimensions(bounds, scale);
                    let selected = match event {
                        Input::PointerButton {
                            button: PointerButton::Primary,
                            phase: Phase::Pressed,
                        } => {
                            let row = hit.and_then(|p| list.row_at(p, bounds, scale));
                            self.list_press = row
                                .filter(|_| scene.capture_owner() == Some(node))
                                .map(|row| (node, row));
                            row
                        }
                        Input::PointerButton {
                            button: PointerButton::Primary,
                            phase: Phase::Released,
                        } => {
                            if let Some((pressed, row)) = released_list
                                && pressed == node
                                && (route.released_capture == Some(node)
                                    || scene.capture_owner() == Some(node))
                                && hit.and_then(|point| list.row_at(point, bounds, scale))
                                    == Some(row)
                            {
                                if list.is_multiple() {
                                    scene.invalidate_content(node);
                                    return Ok(list.toggle_row(node, row));
                                }
                                return Ok(Some(WidgetMessage::ListActivated { node, row }));
                            }
                            None
                        }
                        Input::Key {
                            key: Key::Up | Key::Down,
                            phase: Phase::Pressed,
                        } if !list.labels.is_empty() => {
                            let up = matches!(event, Input::Key { key: Key::Up, .. });
                            list.next_item(up)
                        }
                        Input::Key {
                            key: Key::Enter | Key::Space,
                            phase: Phase::Released,
                        } => {
                            let armed = self.key_press.take();
                            if matches!(event, Input::Key { key, .. } if armed == Some((key, node)))
                            {
                                if list.is_multiple()
                                    && armed.is_some_and(|(key, _)| key == Key::Space)
                                {
                                    if let Some(row) =
                                        list.selected.or_else(|| list.next_item(false))
                                    {
                                        let start =
                                            list.display_of(row).unwrap_or(0) as u64 * row_height;
                                        list.scroll.reveal(
                                            start,
                                            start + row_height,
                                            content,
                                            viewport,
                                        );
                                        scene.invalidate_content(node);
                                        return Ok(list.toggle_row(node, row));
                                    }
                                    return Ok(None);
                                }
                                return Ok(list
                                    .selected
                                    .map(|row| WidgetMessage::ListActivated { node, row }));
                            }
                            None
                        }
                        _ => None,
                    };
                    if let Some(row) = selected {
                        let start = list.display_of(row).unwrap_or(0) as u64 * row_height;
                        list.scroll
                            .reveal(start, start + row_height, content, viewport);
                        scene.invalidate_content(node);
                        if list.selected.replace(row) != Some(row) && !list.is_multiple() {
                            return Ok(Some(WidgetMessage::ListSelected { node, row }));
                        }
                    }
                }
                Some(Widget::VirtualGrid(grid)) => {
                    let (changed, message) = grid.input(node, bounds, scale, event, hit);
                    if changed {
                        scene.invalidate_content(node);
                    }
                    return Ok(message);
                }
                Some(Widget::ScrollArea(area)) => {
                    if area.input(
                        bounds,
                        scale,
                        event,
                        pointer,
                        scene.capture_owner() == Some(node),
                    ) {
                        scene.invalidate_content(node);
                    }
                    return Ok(None);
                }
                Some(Widget::Splitter(split)) => {
                    let Some(container) = scene.widget_bounds(split.container) else {
                        return Ok(None);
                    };
                    let message = split.input(
                        node,
                        bounds,
                        container,
                        event,
                        pointer,
                        scene.capture_owner() == Some(node),
                    );
                    if message.is_some() {
                        scene.invalidate_content(node);
                    }
                    return Ok(message);
                }
                Some(Widget::Outline(outline)) => {
                    let (changed, message) = outline.input(node, bounds, scale, event, hit);
                    if changed {
                        scene.invalidate_content(node);
                    }
                    return Ok(message);
                }
                Some(Widget::Table(table)) => {
                    let input = super::table_view::TablePointer {
                        point: pointer,
                        captured: scene.capture_owner() == Some(node)
                            || route.released_capture == Some(node),
                        hit: hit.is_some(),
                        focus_version: scene.focus_version(),
                    };
                    let (changed, message) = table.input(node, bounds, scale, event, input);
                    if changed {
                        scene.invalidate_content(node);
                    }
                    return Ok(message);
                }
                Some(Widget::PixelCanvas(canvas)) => {
                    let changed = match event {
                        Input::PointerButton {
                            button: PointerButton::Primary,
                            phase: Phase::Pressed,
                        } => {
                            if scene.capture_owner() == Some(node)
                                && let Some(p) = hit
                            {
                                canvas.drag = Some((p, false));
                                self.canvas_drag = Some(node);
                            }
                            false
                        }
                        Input::PointerMoved { position } => {
                            if let Some((last, moved)) = canvas.drag {
                                let changed = canvas.pan(
                                    i64::from(position.x) - i64::from(last.x),
                                    i64::from(position.y) - i64::from(last.y),
                                );
                                canvas.drag = Some((position, moved || position != last));
                                changed
                            } else {
                                false
                            }
                        }
                        Input::PointerButton {
                            button: PointerButton::Primary,
                            phase: Phase::Released,
                        } => {
                            self.canvas_drag = None;
                            if let Some((down, false)) = canvas.drag.take()
                                && let Some(point) = hit.filter(|&p| p == down)
                                && let Some(texel) = canvas.hit_texel(bounds, point)
                            {
                                return Ok(Some(WidgetMessage::CanvasPicked { node, texel }));
                            }
                            false
                        }
                        Input::Scroll {
                            delta_x_px,
                            delta_y_px,
                        } => {
                            let zoom = delta_y_px != 0
                                && hit.is_some_and(|point| {
                                    canvas.zoom_at(bounds, point, delta_y_px < 0)
                                });
                            if zoom {
                                scene.invalidate_content(node);
                            }
                            self.scroll_ancestor(
                                scene,
                                node,
                                scale,
                                delta_x_px,
                                if zoom { 0 } else { delta_y_px },
                            );
                            return Ok(None);
                        }
                        Input::Key {
                            key,
                            phase: Phase::Pressed,
                        } => match key {
                            Key::Left => canvas.pan(-8, 0),
                            Key::Right => canvas.pan(8, 0),
                            Key::Up => canvas.pan(0, -8),
                            Key::Down => canvas.pan(0, 8),
                            Key::ZoomIn | Key::ZoomOut => canvas.zoom_at(
                                bounds,
                                PointPx {
                                    x: ((i64::from(bounds.left) + i64::from(bounds.right)) / 2)
                                        as i32,
                                    y: ((i64::from(bounds.top) + i64::from(bounds.bottom)) / 2)
                                        as i32,
                                },
                                key == Key::ZoomIn,
                            ),
                            _ => false,
                        },
                        _ => false,
                    };
                    if changed {
                        scene.invalidate_content(node);
                    }
                }
                _ => {}
            }
        }
        self.input(scene, event, route, pointer, scale)?
            .map(|event| self.control_message(scene, event))
            .transpose()
    }

    fn cancel_drag(&mut self) {
        if let Some(node) = self.canvas_drag.take()
            && let Some(Widget::PixelCanvas(canvas)) = self.by_node.get_mut(&node)
        {
            canvas.drag = None;
        }
    }
}

impl From<SceneError> for WidgetError {
    fn from(error: SceneError) -> Self {
        Self::Scene(error)
    }
}
