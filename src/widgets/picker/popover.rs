//! Compact, anchored presentation for the same retained picker editors.
use super::*;

pub(in crate::widgets) struct Popover {
    pub(in crate::widgets) popup: NodeId,
    pub(in crate::widgets) name: String,
    pub(super) trigger: NodeId,
    scroll: NodeId,
    clip: NodeId,
    actions: Option<[NodeId; 2]>,
    pub(super) saved_time: Option<CivilTime>,
}

impl Popover {
    pub(super) fn live(&self, scene: &Scene) -> bool {
        [self.trigger, self.popup, self.scroll, self.clip]
            .into_iter()
            .chain(self.actions.into_iter().flatten())
            .all(|node| scene.contains_node(node))
    }
}

fn insert(
    scene: &mut Scene,
    parent: Option<NodeId>,
    visible: bool,
    interactive: bool,
) -> Result<NodeId, WidgetError> {
    Ok(scene.insert(NodeSpec {
        parent,
        visible,
        hit_testable: interactive,
        focusable: interactive,
        bounds: EMPTY,
        fill: TRANSPARENT,
    })?)
}

fn leaf(node: NodeId, width: u32, height: u32) -> LayoutNode<'static> {
    LayoutNode::Leaf {
        node,
        preferred: LogicalSize { width, height },
    }
}

pub(super) struct PopupOptions {
    pub(super) footer: bool,
    pub(super) saved_time: Option<CivilTime>,
    pub(super) minimum_width: u32,
}

impl Widgets {
    /// Mount an anchored picker button. Lay out only the returned button leaf.
    /// Date selection closes the popup; time, DateTime and color require Apply.
    /// Escape or an outside click discards uncommitted edits.
    /// `CalendarRange` is inline-only; use `mount_picker` for it.
    pub fn mount_picker_popup(
        &mut self,
        scene: &mut Scene,
        parent: Option<NodeId>,
        label: &str,
        spec: PickerSpec<'_>,
    ) -> Result<Picker, WidgetError> {
        if matches!(spec, PickerSpec::CalendarRange { .. }) {
            return Err(WidgetError::InvalidPicker);
        }
        Self::check_picker_spec(spec)?;
        self.mount_anchored_picker(
            scene,
            parent,
            label,
            PopupOptions {
                footer: !matches!(spec, PickerSpec::Date { .. }),
                saved_time: if let PickerSpec::Time(time) = spec {
                    Some(time)
                } else {
                    None
                },
                minimum_width: if matches!(spec, PickerSpec::DateTime { .. }) {
                    280
                } else {
                    150
                },
            },
            |widgets, scene, clip, footer| {
                widgets.mount_picker_editor(scene, Some(clip), spec, footer)
            },
        )
    }

    pub(super) fn mount_anchored_picker(
        &mut self,
        scene: &mut Scene,
        parent: Option<NodeId>,
        label: &str,
        options: PopupOptions,
        build_editor: impl FnOnce(
            &mut Self,
            &mut Scene,
            NodeId,
            Option<[Control; 2]>,
        ) -> Result<Picker, WidgetError>,
    ) -> Result<Picker, WidgetError> {
        Self::check_label(label)?;
        let trigger = insert(scene, parent, true, true)?;
        let popup = match insert(scene, None, false, false) {
            Ok(node) => node,
            Err(error) => {
                let _ = scene.remove(trigger);
                return Err(error);
            }
        };
        let mut mounted_editor = None;
        let mut members = vec![trigger, popup];
        let built = (|| {
            self.bind_managed(scene, popup, Widget::Overlay(OverlayKind::Popup))?;
            let scroll = insert(scene, Some(popup), true, true)?;
            members.push(scroll);
            let clip = insert(scene, Some(scroll), true, false)?;
            members.push(clip);
            let footer = if !options.footer {
                None
            } else {
                let apply = insert(scene, Some(popup), true, true)?;
                members.push(apply);
                let cancel = insert(scene, Some(popup), true, true)?;
                members.push(cancel);
                Some([
                    self.picker_popup_button(scene, apply, "Apply", ButtonStyle::Primary)?,
                    self.picker_popup_button(scene, cancel, "Cancel", ButtonStyle::Secondary)?,
                ])
            };
            let editor = build_editor(self, scene, clip, footer)?;
            mounted_editor = Some(editor.node);
            let inner = MeasuredLayout::measure(&editor.layout())
                .map_err(|_| WidgetError::InvalidPicker)?;
            let size = inner.preferred();
            self.bind_managed(
                scene,
                scroll,
                Widget::ScrollArea(Box::new(
                    ScrollArea::new(clip, inner)
                        .with_width_reflow(size.width.min(options.minimum_width)),
                )),
            )?;
            const RIM: u32 = 4;
            const FOOTER: u32 = 29;
            let width = size.width + 8;
            let scroll_leaf = leaf(scroll, width, 8);
            let layout = if let Some([apply, cancel]) = footer {
                let actions = [leaf(apply.node, 92, FOOTER), leaf(cancel.node, 92, FOOTER)];
                MeasuredLayout::measure(&LayoutNode::Strip {
                    axis: StripAxis::Vertical,
                    stretch_child: 0,
                    gap: GAP,
                    children: &[
                        scroll_leaf,
                        LayoutNode::Row {
                            children: &actions,
                            gap: GAP,
                        },
                    ],
                })
            } else {
                MeasuredLayout::measure(&scroll_leaf)
            }
            .map_err(|_| WidgetError::InvalidPicker)?;
            let height = size.height.min(410) + footer.map_or(0, |_| FOOTER + GAP);
            self.layout_overlay_sized(
                scene,
                popup,
                OverlayPlacement::Anchor(trigger),
                layout,
                LogicalSize {
                    width: width + 2 * RIM,
                    height: height + 2 * RIM,
                },
                RIM,
            )?;
            self.picker_popup_button(scene, trigger, label, ButtonStyle::Secondary)?;
            #[cfg(feature = "text-widgets")]
            self.set_text_role(scene, trigger, TextRole::Hint)?;
            let entry = Popover {
                popup,
                name: label.into(),
                trigger,
                scroll,
                clip,
                actions: footer.map(|buttons| buttons.map(|button| button.node)),
                saved_time: options.saved_time,
            };
            self.pickers
                .get_mut(&editor.node)
                .expect("mounted editor")
                .popover = Some(entry);
            self.picker_aliases.insert(trigger, editor.node);
            self.picker_aliases.insert(popup, editor.node);
            self.sync_picker_popup_label(scene, editor.node)?;
            Ok(Picker {
                node: trigger,
                preferred: LogicalSize {
                    width: 160,
                    height: 29,
                },
            })
        })();
        if built.is_err() {
            if let Some(editor) = mounted_editor {
                self.forget_picker(editor);
            }
            let _ = scene.remove(popup);
            let _ = scene.remove(trigger);
            for node in members {
                self.forget_picker_popup_node(node);
            }
        }
        built
    }

    fn picker_popup_button(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        label: &str,
        style: ButtonStyle,
    ) -> Result<Control, WidgetError> {
        let id = self.allocate_picker_control()?;
        self.bind_managed(
            scene,
            node,
            Widget::Control {
                id,
                spec: ControlSpec {
                    enabled: true,
                    kind: ControlKind::Button(style),
                },
                label: label.into(),
                skin: None,
            },
        )?;
        Ok(Control { node, id })
    }

    pub(in crate::widgets) fn picker_popup_value_text(&self, editor: NodeId) -> Option<String> {
        Some(match &self.pickers.get(&editor)?.model {
            Model::Date(date) => {
                let day = date.value;
                format!(
                    "{:04}-{:02}-{:02}",
                    day.month().year(),
                    day.month().month(),
                    day.day()
                )
            }
            Model::Time(time) => {
                let saved = self
                    .picker_popover(editor)?
                    .saved_time
                    .unwrap_or(time.value);
                format!("{:02}:{:02}", saved.hour(), saved.minute())
            }
            Model::DateTime(value) => {
                let (date, time) = value.saved;
                format!(
                    "{:04}-{:02}-{:02} {:02}:{:02}",
                    date.month().year(),
                    date.month().month(),
                    date.day(),
                    time.hour(),
                    time.minute()
                )
            }
            Model::Range(value) => value.saved.label(),
            Model::Period(value) => value.saved.label(),
            #[cfg(feature = "text-widgets")]
            Model::Civil(value) => value.label(),
            #[cfg(feature = "text-widgets")]
            Model::Font(font) => format!("{} {}px", font.saved.family, font.saved.size),
            #[cfg(feature = "text-widgets")]
            Model::Asset(asset) => {
                if asset.symbols.is_some() {
                    return None;
                }
                format!("{} selected", asset.saved.len())
            }
            #[cfg(feature = "text-widgets")]
            Model::Tree(tree) => tree.label(),
            Model::CalendarRange(_) | Model::RangeSlider(_) | Model::Recorder(_) => return None,
            #[cfg(feature = "text-widgets")]
            Model::Number(_) => return None,
            Model::Color(color) => {
                if let Some(gradient) = &color.gradient {
                    return Some(format!("{} stops", gradient.saved.len()));
                }
                let Rgba {
                    red,
                    green,
                    blue,
                    alpha,
                } = color.draft.current();
                format!("#{red:02X}{green:02X}{blue:02X}{alpha:02X}")
            }
        })
    }

    pub(in crate::widgets) fn picker_popup_swatch(&self, node: NodeId) -> Option<Rgba> {
        let editor = self.picker_aliases.get(&node)?;
        let Model::Color(color) = &self.pickers.get(editor)?.model else {
            return None;
        };
        if let Some(gradient) = &color.gradient {
            return Some(gradient::sample_sorted(&gradient.saved, 500));
        }
        Some(color.draft.current())
    }

    pub(in crate::widgets) fn picker_popover(&self, editor: NodeId) -> Option<&Popover> {
        self.pickers.get(&editor)?.popover.as_ref()
    }

    pub(super) fn picker_editor(&self, node: NodeId) -> NodeId {
        self.picker_aliases.get(&node).copied().unwrap_or(node)
    }

    pub(super) fn sync_picker_popup_label(
        &mut self,
        scene: &mut Scene,
        editor: NodeId,
    ) -> Result<(), WidgetError> {
        if let Some(entry) = self.picker_popover(editor)
            && let Some(value) = self.picker_popup_value_text(editor)
        {
            let label = format!("{}  {value}", entry.name);
            self.set_label(scene, entry.trigger, label)?;
        }
        Ok(())
    }

    pub(in crate::widgets) fn picker_trigger_event(
        &mut self,
        scene: &mut Scene,
        trigger: NodeId,
        change: ControlChange,
    ) -> Result<(), WidgetError> {
        let editor = self.picker_editor(trigger);
        let Some(p) = self.pickers.get(&editor) else {
            return Ok(());
        };
        let Some(entry) = p.popover.as_ref() else {
            return Ok(());
        };
        if change != ControlChange::Activated
            || !p.live(scene, editor)
            || scene.modal_root().is_some()
            || scene.widget_clip(trigger).is_none()
        {
            return Ok(());
        }
        #[cfg(feature = "text-widgets")]
        if self.symbol_trigger_blocked(scene, trigger) {
            return Ok(());
        }
        let (popup, scroll) = (entry.popup, entry.scroll);
        let selected = if let Some(date) = p.model.calendar() {
            date.shown
                .cells(date.week_start)
                .iter()
                .position(|day| *day == Some(date.value))
                .map(|i| date.days[i].node)
        } else {
            match &p.model {
                Model::Time(time) => Some(time.hour.node),
                Model::Color(color) => color.hsv.as_ref().map(hsv::Editor::plane),
                #[cfg(feature = "text-widgets")]
                Model::Font(font) => Some(font.query),
                #[cfg(feature = "text-widgets")]
                Model::Asset(asset) => Some(asset.query),
                #[cfg(feature = "text-widgets")]
                Model::Tree(tree) => Some(tree.query),
                _ => None,
            }
        };
        #[cfg(feature = "text-widgets")]
        let selected = match &p.model {
            Model::Civil(value) => value.focus(),
            _ => selected,
        };
        let top = ScrollOffsetPx { x: 0, y: 0 };
        if self
            .scroll_area_offset(scene, scroll)
            .is_some_and(|offset| offset != top)
        {
            self.set_scroll_area_offset(scene, scroll, top)?;
        }
        if self.open_anchored_popup(scene, trigger, popup)? {
            if let Some(Mounted {
                model: Model::DateTime(value),
                ..
            }) = self.pickers.get(&editor)
            {
                // Reveal selections now that the list viewports are arranged.
                for (node, key) in value.time_columns() {
                    self.set_list_selection_keys(scene, node, &[key])?;
                }
            }
            if let Some(Mounted {
                model: Model::Period(period),
                ..
            }) = self.pickers.get(&editor)
            {
                let focus = period.year.node;
                if let Some((node, key)) = period.selected_row() {
                    self.set_list_selection_keys(scene, node, &[key])?;
                }
                if scene.widget_clip(focus).is_some() {
                    self.focus_widget(scene, Some(focus))?;
                }
            }
            #[cfg(feature = "text-widgets")]
            if matches!(
                self.pickers.get(&editor).map(|p| &p.model),
                Some(Model::Font(_))
            ) {
                self.with_font(scene, editor, |_, _, _| Ok(()))?;
            }
            #[cfg(feature = "text-widgets")]
            if let Some(Mounted {
                model: Model::Asset(asset),
                ..
            }) = self.pickers.get(&editor)
            {
                let query = asset.query;
                self.refresh_asset_query(scene, query);
            }
            #[cfg(feature = "text-widgets")]
            if let Some(Mounted {
                model: Model::Tree(tree),
                ..
            }) = self.pickers.get(&editor)
            {
                let query = tree.query;
                self.refresh_tree_query(scene, query);
            }
            if let Some(selected) = selected.filter(|&day| scene.widget_clip(day).is_some()) {
                self.focus_widget(scene, Some(selected))?;
            }
        }
        Ok(())
    }

    // Scene focus traversal only sees placed (unclipped) nodes. Use the
    // popup's measured order so the keyboard can also reach scrolled fields.
    pub(crate) fn picker_popup_tab(
        &mut self,
        scene: &mut Scene,
        direction: crate::scene::FocusDirection,
        scale: f64,
    ) -> Result<bool, WidgetError> {
        let Some(popup) = scene.modal_root() else {
            return Ok(false);
        };
        let Some(picker) = self.pickers.get(&self.picker_editor(popup)) else {
            return Ok(false);
        };
        let Some(entry) = picker.popover.as_ref().filter(|entry| entry.popup == popup) else {
            return Ok(false);
        };
        #[cfg(feature = "text-widgets")]
        if matches!(&picker.model, Model::Color(color) if color.hex.is_some_and(|field| field.composing(self)))
        {
            return Ok(true);
        }
        #[cfg(feature = "text-widgets")]
        if matches!(&picker.model, Model::Civil(value) if value.composing(self)) {
            return Ok(true);
        }
        let (scroll, clip) = (entry.scroll, entry.clip);
        let nodes: Vec<_> = picker
            .leaves()
            .chain(entry.actions.into_iter().flatten())
            .filter(|&node| {
                scene
                    .widget_spec(node)
                    .is_some_and(|spec| spec.visible && spec.focusable)
                    && self.accepts_input_owner(scene, node)
            })
            .collect();
        let index = scene
            .focus()
            .and_then(|focused| nodes.iter().position(|&node| node == focused));
        let Some(node) = (match direction {
            crate::scene::FocusDirection::Forward => {
                index.and_then(|i| nodes.get(i + 1)).or(nodes.first())
            }
            crate::scene::FocusDirection::Backward => index
                .and_then(|i| i.checked_sub(1))
                .and_then(|i| nodes.get(i))
                .or(nodes.last()),
        })
        .copied() else {
            return Ok(false);
        };
        if scene.widget_spec(node).and_then(|node| node.parent) != Some(popup)
            && let (Some(view), Some(target), Some(offset)) = (
                scene.widget_clip(clip),
                scene.widget_bounds(node),
                self.scroll_area_offset(scene, scroll),
            )
        {
            let reveal = |start: i32, end: i32, from: i32, to: i32, current: u64| {
                let delta = if start < from || end.abs_diff(start) > to.abs_diff(from) {
                    i64::from(start) - i64::from(from)
                } else {
                    (i64::from(end) - i64::from(to)).max(0)
                };
                current.saturating_add_signed(delta)
            };
            let desired = ScrollOffsetPx {
                x: reveal(target.left, target.right, view.left, view.right, offset.x),
                y: reveal(target.top, target.bottom, view.top, view.bottom, offset.y),
            };
            if desired != offset && self.set_scroll_area_offset(scene, scroll, desired)? {
                self.reflow_scope(scene, Some(popup), scale)?;
            }
        }
        if scene.widget_clip(node).is_none() {
            return Ok(false);
        }
        self.set_key_press(scene, None);
        self.focus_widget(scene, Some(node))?;
        Ok(true)
    }

    pub(in crate::widgets) fn picker_popup_move_day(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        key: Key,
    ) -> bool {
        let Some(&(editor, Part::Day(index))) = self.picker_parts.get(&node) else {
            return false;
        };
        if !self.picker_popup_selected_day(scene, node) {
            return false;
        }
        let delta = match key {
            Key::Left => -1,
            Key::Right => 1,
            Key::Up => -7,
            Key::Down => 7,
            _ => return false,
        };
        let Some(date) = self
            .pickers
            .get(&editor)
            .and_then(|picker| picker.model.calendar())
        else {
            return false;
        };
        let day = std::iter::successors(index.checked_add_signed(delta), |index| {
            index.checked_add_signed(delta)
        })
        .map_while(|i| date.days.get(i))
        .map(|day| day.node)
        .find(|&node| scene.widget_clip(node).is_some() && self.accepts_input_owner(scene, node));
        if let Some(day) = day {
            self.set_key_press(scene, None);
            let _ = self.focus_widget(scene, Some(day));
        }
        true
    }

    pub(super) fn popup_editor_event(
        &mut self,
        scene: &mut Scene,
        editor: NodeId,
        part: Part,
        change: ControlChange,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        let Some(entry) = self.picker_popover(editor) else {
            return Ok(None);
        };
        let (trigger, popup, saved_time) = (entry.trigger, entry.popup, entry.saved_time);
        if scene.modal_root() != Some(popup) {
            return Ok(None);
        }
        if self.is_gradient(editor)
            && matches!(
                part,
                Part::Apply
                    | Part::Cancel
                    | Part::StopOffset
                    | Part::StopBrowse(_)
                    | Part::StopAdd
                    | Part::StopRemove
            )
        {
            return self.gradient_event(scene, editor, part, change);
        }
        #[cfg(feature = "text-widgets")]
        if matches!(
            self.pickers.get(&editor).map(|p| &p.model),
            Some(Model::Civil(_))
        ) {
            return self.civil_popup_event(scene, editor, part, change);
        }
        if matches!(
            self.pickers.get(&editor).map(|p| &p.model),
            Some(Model::Range(_) | Model::Period(_))
        ) {
            return self.span_event(scene, editor, trigger, popup, part, change);
        }
        #[cfg(feature = "text-widgets")]
        if matches!(
            self.pickers.get(&editor).map(|p| &p.model),
            Some(Model::Font(_))
        ) {
            return self.font_event(scene, editor, trigger, popup, part, change);
        }
        #[cfg(feature = "text-widgets")]
        if matches!(
            self.pickers.get(&editor).map(|p| &p.model),
            Some(Model::Asset(_))
        ) {
            return self.asset_event(scene, editor, trigger, popup, part, change);
        }
        #[cfg(feature = "text-widgets")]
        if matches!(
            self.pickers.get(&editor).map(|p| &p.model),
            Some(Model::Tree(_))
        ) {
            return self.tree_event(scene, editor, trigger, popup, part, change);
        }
        if let Some(saved) = saved_time {
            return match (part, change) {
                (Part::Apply, ControlChange::Activated) => {
                    let p = self.pickers.get_mut(&editor).expect("popup editor");
                    let Model::Time(time) = &p.model else {
                        return Err(WidgetError::InvalidPicker);
                    };
                    let time = time.value;
                    p.popover.as_mut().expect("popup editor").saved_time = Some(time);
                    self.sync_picker_popup_label(scene, editor)?;
                    self.close_overlay(scene, popup)?;
                    Ok((saved != time).then_some(WidgetMessage::PickerChanged {
                        node: trigger,
                        change: PickerChange::Time(time),
                    }))
                }
                (Part::Cancel, ControlChange::Activated) => {
                    self.set_picker_value(scene, editor, PickerValue::Time(saved))?;
                    self.close_overlay(scene, popup)?;
                    Ok(None)
                }
                _ => {
                    self.inline_picker_event(scene, editor, part, change)?;
                    Ok(None)
                }
            };
        }
        if let Some(Model::DateTime(value)) = self.pickers.get(&editor).map(|picker| &picker.model)
        {
            let saved = value.saved;
            let (date, time) = (value.calendar.value, value.time);
            return match (part, change) {
                (Part::Apply, ControlChange::Activated) => {
                    self.set_picker_value(scene, editor, PickerValue::DateTime { date, time })?;
                    self.close_overlay(scene, popup)?;
                    Ok(
                        (saved != (date, time)).then_some(WidgetMessage::PickerChanged {
                            node: trigger,
                            change: PickerChange::DateTime { date, time },
                        }),
                    )
                }
                (Part::Cancel, ControlChange::Activated) => {
                    Ok(self.dismiss_picker_popup(scene, popup, false)?.flatten())
                }
                _ => self.inline_picker_event(scene, editor, part, change),
            };
        }
        let event = self.inline_picker_event(scene, editor, part, change)?;
        if event.is_some() {
            self.sync_picker_popup_label(scene, editor)?;
        }
        if matches!(
            (part, change),
            (
                Part::Day(_),
                ControlChange::Activated | ControlChange::Selected { .. }
            )
        ) || matches!(
            event,
            Some(WidgetMessage::PickerChanged {
                change: PickerChange::Color(ColorChange::Committed(_) | ColorChange::Cancelled(_)),
                ..
            })
        ) {
            // Also close on an unchanged date selection, which emits no event.
            self.close_overlay(scene, popup)?;
        }
        Ok(event.map(|event| self.rekey_picker_message(editor, event)))
    }

    pub(super) fn rekey_picker_message(
        &self,
        editor: NodeId,
        message: WidgetMessage,
    ) -> WidgetMessage {
        match (self.picker_popover(editor), message) {
            (Some(entry), WidgetMessage::PickerChanged { change, .. }) => {
                WidgetMessage::PickerChanged {
                    node: entry.trigger,
                    change,
                }
            }
            (_, message) => message,
        }
    }

    pub(in crate::widgets) fn picker_popup_selected_day(&self, scene: &Scene, day: NodeId) -> bool {
        let Some(&(editor, Part::Day(_))) = self.picker_parts.get(&day) else {
            return false;
        };
        self.picker_popover(editor)
            .is_some_and(|entry| scene.modal_root() == Some(entry.popup))
    }

    pub(in crate::widgets) fn dismiss_picker_popup(
        &mut self,
        scene: &mut Scene,
        popup: NodeId,
        escape: bool,
    ) -> Result<Option<Option<WidgetMessage>>, WidgetError> {
        let editor = self.picker_editor(popup);
        let Some(picker) = self.pickers.get(&editor) else {
            return Ok(None);
        };
        let Some(entry) = picker.popover.as_ref().filter(|entry| entry.popup == popup) else {
            return Ok(None);
        };
        let (reset, color) = match &picker.model {
            Model::Date(date) => (Some(PickerValue::Date(date.value)), false),
            Model::Time(_) => (entry.saved_time.map(PickerValue::Time), false),
            Model::DateTime(value) => (
                Some(PickerValue::DateTime {
                    date: value.saved.0,
                    time: value.saved.1,
                }),
                false,
            ),
            Model::Range(range) => {
                let saved = range.saved;
                #[cfg(feature = "text-widgets")]
                if range.composing(self) {
                    if escape {
                        return Ok(Some(None));
                    }
                    for node in range.inputs {
                        if let Some(field) = self.text_field_mut(node) {
                            field.cancel();
                        }
                    }
                }
                self.set_picker_value(scene, editor, PickerValue::DateRange(saved))?;
                self.close_overlay(scene, popup)?;
                return Ok(Some(None));
            }
            Model::Period(period) => (Some(PickerValue::Period(period.saved)), false),
            Model::Color(_) => (None, true),
            #[cfg(feature = "text-widgets")]
            Model::Font(font) => {
                self.dismiss_font(scene, editor, popup, font.query, escape)?;
                return Ok(Some(None));
            }
            #[cfg(feature = "text-widgets")]
            Model::Asset(asset) => {
                self.dismiss_asset(scene, editor, popup, asset.query, escape)?;
                return Ok(Some(None));
            }
            #[cfg(feature = "text-widgets")]
            Model::Tree(tree) => {
                self.dismiss_tree(scene, editor, popup, tree.query, escape)?;
                return Ok(Some(None));
            }
            #[cfg(feature = "text-widgets")]
            Model::Civil(_) => {
                self.dismiss_civil(scene, editor, escape)?;
                return Ok(Some(None));
            }
            Model::CalendarRange(_) | Model::RangeSlider(_) | Model::Recorder(_) => {
                return Ok(None);
            }
            #[cfg(feature = "text-widgets")]
            Model::Number(_) => return Ok(None),
        };
        if color {
            #[cfg(feature = "text-widgets")]
            if let Model::Color(color) = &picker.model
                && let Some(hex) = color.hex.filter(|hex| hex.composing(self))
            {
                if escape {
                    return Ok(Some(None));
                }
                if let Some(field) = self.text_field_mut(hex.field) {
                    field.cancel();
                }
                scene.invalidate_content(hex.field);
            }
            #[cfg(not(feature = "text-widgets"))]
            let _ = escape;
        }
        if self.is_gradient(editor) {
            self.gradient_event(scene, editor, Part::Cancel, ControlChange::Activated)?;
            return Ok(Some(None));
        }
        let event = if let Some(value) = reset {
            self.set_picker_value(scene, editor, value)?;
            None
        } else {
            // The inline Escape path is bypassed for popup editors. Cancel there
            // only undoes the draft, so close and restore focus here.
            self.inline_picker_event(scene, editor, Part::Cancel, ControlChange::Activated)?
        };
        self.sync_picker_popup_label(scene, editor)?;
        self.close_overlay(scene, popup)?;
        Ok(Some(
            event.map(|event| self.rekey_picker_message(editor, event)),
        ))
    }

    pub(in crate::widgets) fn retire_picker_popups(
        &mut self,
        scene: &mut Scene,
    ) -> Result<(), WidgetError> {
        while let Some(editor) = self.pickers.iter().find_map(|(&node, picker)| {
            (picker.popover.is_some() && !picker.live(scene, node)).then_some(node)
        }) {
            let entry = self
                .pickers
                .get_mut(&editor)
                .and_then(|picker| picker.popover.take())
                .expect("popup editor");
            if scene.contains_node(entry.popup) {
                self.close_overlay(scene, entry.popup)?;
                scene.remove(entry.popup)?;
            }
            if scene.contains_node(entry.trigger) {
                scene.remove(entry.trigger)?;
            }
            self.forget_picker(editor);
            for node in [entry.trigger, entry.popup, entry.scroll, entry.clip]
                .into_iter()
                .chain(entry.actions.into_iter().flatten())
            {
                self.forget_picker_popup_node(node);
            }
            self.reconcile_input_owners(scene);
        }
        Ok(())
    }

    fn forget_picker(&mut self, editor: NodeId) {
        let Some(picker) = self.pickers.remove(&editor) else {
            return;
        };
        if let Some(date) = picker.model.calendar() {
            self.picker_groups.remove(&date.group);
        }
        for node in picker.leaves().chain(std::iter::once(editor)) {
            self.forget_picker_popup_node(node);
        }
    }

    fn forget_picker_popup_node(&mut self, node: NodeId) {
        self.by_node.remove(&node);
        self.picker_aliases.remove(&node);
        self.picker_parts.remove(&node);
        self.overlay_layouts.remove(&node);
        self.label_formats.remove(&node);
        self.forget_icons(node);
        self.text_roles.remove(&node);
        self.scroll_areas.retain(|&id| id != node);
        #[cfg(feature = "text-widgets")]
        self.text_action_guards.remove(&node);
        #[cfg(feature = "accessibility")]
        self.accessible_names.remove(&node);
    }
}

#[cfg(test)]
#[path = "popover_tests.rs"]
mod tests;
