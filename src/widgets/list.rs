//! The retained, keyed list model and virtual row geometry.

use std::ops::ControlFlow;

use super::*;

/// A source row identity within one list. It is not a display position or a
/// cross-list handle. Keyed lists retain it until the row is removed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RowIndex(pub usize);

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
    labels: Vec<String>,
    pub(super) selected: Option<RowIndex>,
    multiple: Option<super::row_selection::RowSelection>,
    directory: Option<Box<super::list_rows::ListDirectory>>,
    pub(super) scroll: ScrollView,
    #[cfg(feature = "text-widgets")]
    pub(super) search: Option<NodeId>,
    row_height: u16,
    reorderable: bool,
    #[cfg(feature = "accessibility")]
    pub(super) activate_on_ax_click: bool,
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
            reorderable: false,
            #[cfg(feature = "accessibility")]
            activate_on_ax_click: false,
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

    /// Opt in to immediate activation from an accessibility Click on a
    /// single-select row, matching a pointer click or keyboard Enter.
    /// Arrows still only select. Multiple selection still toggles on Click.
    pub fn with_ax_click_activation(self) -> Self {
        #[cfg(feature = "accessibility")]
        {
            Self {
                activate_on_ax_click: true,
                ..self
            }
        }
        #[cfg(not(feature = "accessibility"))]
        self
    }

    /// Label by the stable source index carried in list messages, not display position.
    pub fn label(&self, row: RowIndex) -> Option<&str> {
        let slot = match &self.directory {
            Some(order) => order.slot_of(row)?,
            None => row.0,
        };
        self.labels.get(slot).map(String::as_str)
    }

    pub fn source_at(&self, display: usize) -> Option<RowIndex> {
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

    pub fn is_section(&self, row: RowIndex) -> bool {
        self.directory.as_ref().and_then(|order| order.kind(row))
            == Some(super::ListRowKind::Section)
    }

    pub(super) fn is_keyed(&self) -> bool {
        self.directory.is_some()
    }

    pub(super) fn is_disabled_row(&self, row: RowIndex) -> bool {
        self.directory.as_ref().and_then(|order| order.kind(row)) == Some(ListRowKind::Disabled)
    }

    fn row_accepts_input(&self, row: RowIndex) -> bool {
        self.display_of(row).is_some() && !self.is_section(row) && !self.is_disabled_row(row)
    }

    pub(super) fn next_item(&self, up: bool) -> Option<RowIndex> {
        let current = self.selected.and_then(|row| self.display_of(row));
        let item = |index| {
            self.source_at(index)
                .filter(|&row| self.row_accepts_input(row))
        };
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

    /// Opt into pointer drag and Alt/Option+Up/Down reordering. Only keyed
    /// lists from `from_rows` are eligible. Disabled rows and sections can
    /// serve as anchors but never move. Changes emit `ListReordered`.
    pub fn with_reordering(mut self) -> Result<Self, WidgetError> {
        if !self.is_keyed() {
            return Err(WidgetError::InvalidList);
        }
        self.reorderable = true;
        Ok(self)
    }

    fn insertion_slot(&self, position: PointPx, bounds: RectPx, scale: f64) -> Option<usize> {
        if !bounds.contains(position) {
            return None;
        }
        let (height, content, viewport) = self.dimensions(bounds, scale);
        let y = u64::from(position.y.abs_diff(bounds.top)) + self.scroll.offset(content, viewport);
        Some(((y + height / 2) / height).min(self.labels.len() as u64) as usize)
    }

    pub(super) fn insertion_y(&self, slot: usize, bounds: RectPx, scale: f64) -> i32 {
        let (height, content, viewport) = self.dimensions(bounds, scale);
        let y = i64::from(bounds.top) + (height * slot as u64) as i64
            - self.scroll.offset(content, viewport) as i64;
        y.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
    }

    fn reorder_row(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        visual: (RectPx, f64),
        row: RowIndex,
        slot: usize,
    ) -> Option<WidgetMessage> {
        let directory = self.directory.as_mut()?;
        let row_key = directory.key(row)?;
        let before = directory.source_at(slot).and_then(|r| directory.key(r));
        if !directory.move_before(row_key, before).ok()? {
            return None;
        }
        let display = directory.display_of(row)? as u64;
        let (height, content, viewport) = self.dimensions(visual.0, visual.1);
        let top = display * height;
        self.scroll.reveal(top, top + height, content, viewport);
        scene.invalidate_content(node);
        Some(WidgetMessage::ListReordered {
            node,
            row: row_key,
            before,
        })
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

    #[cfg(feature = "text-widgets")]
    pub(super) fn item_count(&self) -> usize {
        (0..self.labels.len())
            .filter_map(|i| self.source_at(i))
            .filter(|&row| !self.is_section(row))
            .count()
    }

    pub(super) fn is_selected(&self, row: RowIndex) -> bool {
        self.multiple
            .as_ref()
            .map_or(self.selected == Some(row), |set| set.contains(row.0))
    }

    pub(super) fn toggle_row(&mut self, node: NodeId, row: RowIndex) -> Option<WidgetMessage> {
        if !self.row_accepts_input(row) {
            return None;
        }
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

    pub(super) fn row_at(&self, position: PointPx, bounds: RectPx, scale: f64) -> Option<RowIndex> {
        if !bounds.contains(position) {
            return None;
        }
        let (height, content, viewport) = self.dimensions(bounds, scale);
        let index = (u64::from(position.y.abs_diff(bounds.top))
            + self.scroll.offset(content, viewport))
            / height;
        self.source_at(usize::try_from(index).ok()?)
            .filter(|&row| self.row_accepts_input(row))
    }
}

impl Widgets {
    pub(super) fn take_list_press(&mut self, scene: &mut Scene) -> Option<ListPress> {
        let press = self.list_press.take()?;
        if press.insertion.is_some() {
            scene.invalidate_content(press.node);
        }
        Some(press)
    }

    /// A wheel event can change the row under a stationary captured pointer.
    pub(super) fn refresh_list_drop(
        &mut self,
        scene: &mut Scene,
        pointer: Option<PointPx>,
        scale: f64,
    ) {
        let Some(press) = self.list_press.filter(|press| press.dragging) else {
            return;
        };
        let insertion = pointer
            .filter(|&point| self.widget_hit_test(scene, point, scale) == Some(press.node))
            .and_then(|point| {
                let Some(Widget::List(list)) = self.by_node.get(&press.node) else {
                    return None;
                };
                list.insertion_slot(point, scene.widget_bounds(press.node)?, scale)
            });
        if let Some(armed) = &mut self.list_press
            && armed.insertion != insertion
        {
            armed.insertion = insertion;
            scene.invalidate_content(armed.node);
        }
    }

    fn clear_list_press_for(&mut self, scene: &mut Scene, node: NodeId) {
        if self.list_press.is_some_and(|press| press.node == node) {
            self.take_list_press(scene);
        }
    }

    pub(super) fn is_select_chip_list(&self, _node: NodeId) -> bool {
        #[cfg(feature = "text-widgets")]
        {
            matches!(
                self.select_parts.get(&_node),
                Some((_, super::select::Part::Chips))
            )
        }
        #[cfg(not(feature = "text-widgets"))]
        {
            false
        }
    }

    #[cfg(feature = "text-widgets")]
    pub(super) fn keep_asset_list_cursor(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        key: RowKey,
    ) -> Result<(), WidgetError> {
        let bounds = scene
            .widget_bounds(node)
            .ok_or(WidgetError::UnknownNode { node })?;
        let Some(Widget::List(view)) = self.by_node.get_mut(&node) else {
            return Err(WidgetError::InvalidList);
        };
        if let Some(row) = view.directory.as_ref().and_then(|dir| dir.row_for_key(key)) {
            view.selected = Some(row);
            let (step, content, viewport) = view.dimensions(bounds, self.dropdown_scale);
            let top = view.display_of(row).expect("live cursor") as u64 * step;
            view.scroll.reveal(top, top + step, content, viewport);
            scene.invalidate_content(node);
        }
        Ok(())
    }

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

    /// Replace the contents and order of a keyed list, preserving the bound
    /// node, surviving row identities and selections. Invalid rows, duplicate
    /// keys or a foreign node leave the old list unchanged. No callback is queued.
    pub fn replace_list_rows(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        rows: Vec<ListRow>,
    ) -> Result<bool, WidgetError> {
        let bounds = scene
            .widget_bounds(node)
            .ok_or(WidgetError::UnknownNode { node })?;
        let Some(Widget::List(list)) = self.by_node.get_mut(&node) else {
            return Err(WidgetError::InvalidList);
        };
        let old = list.directory.as_ref().ok_or(WidgetError::InvalidList)?;
        let (_, old_content, viewport) = list.dimensions(bounds, self.dropdown_scale);
        let offset = list.scroll.offset(old_content, viewport);
        if old.matches_prefix(&list.labels, &rows) {
            if rows.len() == list.labels.len() {
                return Ok(false);
            }
            for row in &rows[list.labels.len()..] {
                Self::check_label(&row.label)?;
            }
            list.directory
                .as_mut()
                .expect("checked keyed list")
                .append_suffix(&mut list.labels, rows)?;
        } else {
            for row in &rows {
                Self::check_label(&row.label)?;
            }
            let (mut directory, labels) = super::list_rows::ListDirectory::new(rows)?;
            directory.keep_source_ids(old)?;
            let survives = |row| directory.kind(row) == Some(ListRowKind::Item);
            list.selected = list.selected.filter(|&row| survives(row));
            if let Some(selected) = &mut list.multiple {
                let mut kept = super::row_selection::RowSelection::default();
                for row in selected.iter().filter(|&row| survives(RowIndex(row))) {
                    kept.set(row, true);
                }
                *selected = kept;
            }
            list.labels = labels;
            list.directory = Some(Box::new(directory));
        }
        let (_, content, viewport) = list.dimensions(bounds, self.dropdown_scale);
        list.scroll.set_offset(offset, content, viewport);
        self.clear_list_press_for(scene, node);
        if self.key_press.is_some_and(|press| press.node == node) {
            self.set_key_press(scene, None);
        }
        scene.invalidate_content(node);
        Ok(true)
    }

    /// Set selection by key without activating a row. An empty slice clears
    /// it; single-selection lists accept at most one key. Every key must name
    /// a distinct item in this bound keyed list. The first selected row in
    /// display order becomes the cursor and is revealed.
    /// The reveal is inside the list's own viewport, not through an arbitrary
    /// ancestor clip. Size the list to its viewport or scroll its parent too.
    pub fn set_list_selection_keys(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        keys: &[RowKey],
    ) -> Result<bool, WidgetError> {
        let bounds = scene
            .widget_bounds(node)
            .ok_or(WidgetError::UnknownNode { node })?;
        let Some(Widget::List(list)) = self.by_node.get_mut(&node) else {
            return Err(WidgetError::InvalidList);
        };
        let dir = list.directory.as_ref().ok_or(WidgetError::InvalidList)?;
        if !list.is_multiple() && keys.len() > 1 {
            return Err(WidgetError::InvalidList);
        }
        let mut selection = super::row_selection::RowSelection::default();
        let mut first = None;
        for key in keys {
            let row = dir
                .row_for_key(*key)
                .filter(|&row| dir.kind(row) == Some(ListRowKind::Item))
                .ok_or(WidgetError::InvalidList)?;
            if !selection.set(row.0, true) {
                return Err(WidgetError::InvalidList);
            }
            let display = dir.display_of(row).expect("live list row");
            first = Some(first.map_or((display, row), |old: (usize, RowIndex)| {
                old.min((display, row))
            }));
        }
        let cursor = first.map(|(_, row)| row);
        let changed = list.selected != cursor
            || list
                .multiple
                .as_ref()
                .is_some_and(|set| !set.iter().eq(selection.iter()));
        if changed {
            list.selected = cursor;
            if list.is_multiple() {
                list.multiple = Some(selection);
            }
        }
        let scrolled = first.is_some_and(|(display, _)| {
            let (row, content, viewport) = list.dimensions(bounds, self.dropdown_scale);
            let start = display as u64 * row;
            let old = list.scroll.offset(content, viewport);
            list.scroll.reveal(start, start + row, content, viewport);
            old != list.scroll.offset(content, viewport)
        });
        if changed {
            self.clear_list_press_for(scene, node);
            if self.key_press.is_some_and(|press| press.node == node) {
                self.set_key_press(scene, None);
            }
        }
        if changed || scrolled {
            scene.invalidate_content(node);
        }
        Ok(changed || scrolled)
    }

    /// Selected row keys in display order, excluding an unselected cursor row.
    /// Returns `None` if this node is not a keyed list.
    pub fn list_selected_keys(&self, node: NodeId) -> Option<Vec<RowKey>> {
        let Some(Widget::List(list)) = self.by_node.get(&node) else {
            return None;
        };
        list.directory.as_ref()?;
        self.list_selection(node)?
            .into_iter()
            .map(|row| self.list_row_key(node, row))
            .collect()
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
        self.clear_list_press_for(scene, node);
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

#[derive(Clone, Copy)]
pub(super) struct ListPress {
    pub(super) node: NodeId,
    row: RowIndex,
    pub(super) capture_version: u64,
    pub(super) origin: Option<PointPx>,
    dragging: bool,
    pub(super) insertion: Option<usize>,
}

/// The capture information needed to distinguish pointer activation from a passive release.
pub(super) struct ListInput {
    pub(super) node: NodeId,
    pub(super) bounds: RectPx,
    pub(super) scale: f64,
    pub(super) event: Input,
    pub(super) hit: Option<PointPx>,
    pub(super) last_press: Option<ListPress>,
    pub(super) released_capture: Option<NodeId>,
}

impl List {
    pub(super) fn input(
        &mut self,
        scene: &mut Scene,
        context: ListInput,
        key_press: &mut Option<KeyPress>,
        list_press: &mut Option<ListPress>,
    ) -> ControlFlow<Option<WidgetMessage>> {
        let ListInput {
            node,
            bounds,
            scale,
            event,
            hit,
            last_press,
            released_capture,
        } = context;
        let (row_height, content, viewport) = self.dimensions(bounds, scale);
        let selected = match event {
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Pressed,
            } => {
                let row = hit.and_then(|p| self.row_at(p, bounds, scale));
                if let Some(old) = list_press.take().filter(|old| old.insertion.is_some()) {
                    scene.invalidate_content(old.node);
                }
                *list_press = row
                    .filter(|_| scene.capture_owner() == Some(node))
                    .map(|row| ListPress {
                        node,
                        row,
                        capture_version: scene.capture_version(),
                        origin: hit.filter(|_| self.reorderable),
                        dragging: false,
                        insertion: None,
                    });
                row
            }
            Input::PointerMoved { position } => {
                if let Some(press) = list_press.as_mut().filter(|press| press.node == node)
                    && let Some(origin) = press.origin
                {
                    let threshold = (4. * scale).round().clamp(1., f64::from(u32::MAX)) as u32;
                    press.dragging |= origin.y.abs_diff(position.y) >= threshold;
                    let insertion = hit
                        .filter(|_| press.dragging)
                        .and_then(|point| self.insertion_slot(point, bounds, scale));
                    if press.insertion != insertion {
                        press.insertion = insertion;
                        scene.invalidate_content(node);
                    }
                }
                None
            }
            Input::PointerLeft => {
                if let Some(press) = list_press.as_mut().filter(|press| press.node == node)
                    && press.insertion.take().is_some()
                {
                    scene.invalidate_content(node);
                }
                None
            }
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Released,
            } => {
                let version = scene.capture_version();
                if let Some(press) = last_press
                    && press.node == node
                    && ((scene.capture_owner() == Some(node) && version == press.capture_version)
                        || (released_capture == Some(node)
                            && version == press.capture_version.wrapping_add(1)))
                {
                    if press.dragging {
                        let message = hit
                            .and_then(|point| self.insertion_slot(point, bounds, scale))
                            // A programmatic rearrangement may move rows between
                            // the last marker update and the physical release.
                            .filter(|&slot| press.insertion == Some(slot))
                            .and_then(|slot| {
                                self.reorder_row(scene, node, (bounds, scale), press.row, slot)
                            });
                        return ControlFlow::Break(message);
                    }
                    if hit.and_then(|point| self.row_at(point, bounds, scale)) != Some(press.row) {
                        return ControlFlow::Break(None);
                    }
                    let row = press.row;
                    if self.is_multiple() {
                        if self.selected != Some(row)
                            && key_press.is_some_and(|arm| arm.node == node)
                        {
                            *key_press = None;
                        }
                        scene.invalidate_content(node);
                        return ControlFlow::Break(self.toggle_row(node, row));
                    }
                    return ControlFlow::Break(Some(WidgetMessage::ListActivated { node, row }));
                }
                None
            }
            Input::Key {
                key: Key::MoveUp | Key::MoveDown,
                phase: Phase::Pressed,
            } if self.reorderable => {
                let message = self.selected.and_then(|row| {
                    let display = self.display_of(row)?;
                    let slot = if matches!(
                        event,
                        Input::Key {
                            key: Key::MoveUp,
                            ..
                        }
                    ) {
                        display.checked_sub(1)?
                    } else {
                        display
                            .checked_add(2)
                            .filter(|slot| *slot <= self.labels.len())?
                    };
                    self.reorder_row(scene, node, (bounds, scale), row, slot)
                });
                if message.is_some() {
                    *key_press = None;
                    if list_press.is_some_and(|press| press.node == node) {
                        *list_press = None;
                    }
                }
                return ControlFlow::Break(message);
            }
            Input::Key {
                key: Key::Up | Key::Down,
                phase: Phase::Pressed,
            } if !self.labels.is_empty() => {
                let up = matches!(event, Input::Key { key: Key::Up, .. });
                let next = self.next_item(up);
                if next != self.selected && key_press.is_some_and(|press| press.node == node) {
                    *key_press = None;
                }
                next
            }
            Input::Key {
                key: Key::Enter | Key::Space,
                phase: Phase::Released,
            } => {
                let armed = key_press.take();
                if let Some(press) = armed
                    && matches!(event, Input::Key { key, .. } if press.key == key)
                    && press.node == node
                    && press.focus_version == scene.focus_version()
                {
                    if self.is_multiple() && press.key == Key::Space {
                        if let Some(row) = self.selected.or_else(|| self.next_item(false)) {
                            let start = self.display_of(row).unwrap_or(0) as u64 * row_height;
                            self.scroll
                                .reveal(start, start + row_height, content, viewport);
                            scene.invalidate_content(node);
                            return ControlFlow::Break(self.toggle_row(node, row));
                        }
                        return ControlFlow::Break(None);
                    }
                    return ControlFlow::Break(
                        self.selected
                            .map(|row| WidgetMessage::ListActivated { node, row }),
                    );
                }
                None
            }
            _ => None,
        };
        if let Some(row) = selected {
            let start = self.display_of(row).unwrap_or(0) as u64 * row_height;
            self.scroll
                .reveal(start, start + row_height, content, viewport);
            scene.invalidate_content(node);
            if self.selected.replace(row) != Some(row) {
                if key_press.is_some_and(|press| press.node == node) {
                    *key_press = None;
                }
                if !self.is_multiple() {
                    return ControlFlow::Break(Some(WidgetMessage::ListSelected { node, row }));
                }
            }
        }
        ControlFlow::Continue(())
    }
}

#[cfg(test)]
mod tests;
