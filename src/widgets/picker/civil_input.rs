//! Exact civil date/time fields and bounded calendar navigation.
use super::*;
use crate::text::{Edit, TextOptions};

/// Inclusive civil bounds, independent of offsets and time zones. Time bounds
/// are a daily interval; choose a different validation layer for instant bounds.
#[derive(Clone, Copy, Debug, Default)]
pub struct CivilLimits<'a> {
    pub dates: Option<DateSpan>,
    pub times: Option<(CivilTime, CivilTime)>,
    pub disabled_dates: &'a [CivilDate],
}

struct Limits {
    dates: Option<DateSpan>,
    times: Option<(CivilTime, CivilTime)>,
    disabled: Vec<CivilDate>,
}

impl Limits {
    fn new(limits: CivilLimits<'_>, value: PickerValue) -> Result<Self, WidgetError> {
        let (date, time) = civil_parts(value).ok_or(WidgetError::InvalidPicker)?;
        if limits.disabled_dates.len() > 16_384
            || limits
                .dates
                .is_some_and(|span| span.start > span.end || date.is_none())
            || (!limits.disabled_dates.is_empty() && date.is_none())
            || limits
                .times
                .is_some_and(|(min, max)| min > max || time.is_none())
        {
            return Err(WidgetError::InvalidPicker);
        }
        let mut disabled = limits.disabled_dates.to_vec();
        disabled.sort_unstable();
        disabled.dedup();
        let limits = Self {
            dates: limits.dates,
            times: limits.times,
            disabled,
        };
        if date.is_some_and(|value| !limits.date(value))
            || time.is_some_and(|value| !limits.time(value))
        {
            return Err(WidgetError::InvalidPicker);
        }
        Ok(limits)
    }

    fn date(&self, date: CivilDate) -> bool {
        self.dates
            .is_none_or(|range| (range.start..=range.end).contains(&date))
            && self.disabled.binary_search(&date).is_err()
    }

    fn month(&self, month: CivilMonth) -> bool {
        self.dates
            .is_none_or(|range| (range.start.month()..=range.end.month()).contains(&month))
    }

    fn time(&self, time: CivilTime) -> bool {
        self.times
            .is_none_or(|(min, max)| (min..=max).contains(&time))
    }
}

fn civil_parts(value: PickerValue) -> Option<(Option<CivilDate>, Option<CivilTime>)> {
    Some(match value {
        PickerValue::Date(date) => (Some(date), None),
        PickerValue::Time(time) => (None, Some(time)),
        PickerValue::DateTime { date, time } => (Some(date), Some(time)),
        _ => return None,
    })
}

fn time_text(time: CivilTime) -> String {
    format!("{:02}:{:02}", time.hour(), time.minute())
}
fn month_text(month: CivilMonth) -> String {
    format!("{:04}-{:02}", month.year(), month.month())
}
fn digits(s: &str, length: usize) -> bool {
    s.len() == length && s.bytes().all(|b| b.is_ascii_digit())
}
fn parse_time(text: &str) -> Option<CivilTime> {
    let (hour, minute) = text.trim().split_once(':')?;
    if !digits(hour, 2) || !digits(minute, 2) {
        return None;
    }
    CivilTime::new(hour.parse().ok()?, minute.parse().ok()?).ok()
}
fn parse_month(text: &str) -> Option<CivilMonth> {
    let (year, month) = text.trim().split_once('-')?;
    if !digits(year, 4) || !digits(month, 2) {
        return None;
    }
    CivilMonth::new(year.parse().ok()?, month.parse().ok()?).ok()
}

pub(super) struct Civil {
    pub(super) saved: PickerValue,
    pub(super) calendar: Option<Date>,
    limits: Limits,
    date: Option<NodeId>,
    time: Option<NodeId>,
    jump: Option<NodeId>,
    apply: Control,
    go: Option<Control>,
    status: NodeId,
}

impl Civil {
    pub(super) fn focus(&self) -> Option<NodeId> {
        self.date.or(self.time)
    }

    pub(super) fn label(&self) -> String {
        match self.saved {
            PickerValue::Date(date) => span::day_text(date),
            PickerValue::Time(time) => time_text(time),
            PickerValue::DateTime { date, time } => {
                format!("{} {}", span::day_text(date), time_text(time))
            }
            _ => unreachable!(),
        }
    }

    fn fields(&self) -> impl Iterator<Item = NodeId> {
        [self.date, self.time, self.jump].into_iter().flatten()
    }

    pub(super) fn composing(&self, widgets: &Widgets) -> bool {
        self.fields()
            .any(|id| widgets.text_field(id).is_some_and(TextField::composing))
    }

    fn read_date(&self, widgets: &Widgets) -> Option<CivilDate> {
        let value = widgets.text_editor(self.date?)?.text();
        span::parse_date(value).filter(|&date| self.limits.date(date))
    }

    fn read_time(&self, widgets: &Widgets) -> Option<CivilTime> {
        let value = widgets.text_editor(self.time?)?.text();
        parse_time(value).filter(|&time| self.limits.time(time))
    }

    fn read_jump(&self, widgets: &Widgets) -> Option<CivilMonth> {
        let value = widgets.text_editor(self.jump?)?.text();
        parse_month(value).filter(|&month| self.limits.month(month))
    }

    fn draft(&self, widgets: &Widgets) -> Option<PickerValue> {
        Some(match (self.date, self.time) {
            (Some(_), Some(_)) => PickerValue::DateTime {
                date: self.read_date(widgets)?,
                time: self.read_time(widgets)?,
            },
            (Some(_), None) => PickerValue::Date(self.read_date(widgets)?),
            (None, Some(_)) => PickerValue::Time(self.read_time(widgets)?),
            (None, None) => return None,
        })
    }

    pub(super) fn reset(&mut self, value: PickerValue) -> Result<(), WidgetError> {
        let (date, time) = civil_parts(value).ok_or(WidgetError::InvalidPicker)?;
        if date.is_some() != self.date.is_some()
            || time.is_some() != self.time.is_some()
            || date.is_some_and(|date| !self.limits.date(date))
            || time.is_some_and(|time| !self.limits.time(time))
        {
            return Err(WidgetError::InvalidPicker);
        }
        self.saved = value;
        if let (Some(date), Some(calendar)) = (date, &mut self.calendar) {
            calendar.value = date;
            calendar.shown = date.month();
        }
        Ok(())
    }

    fn update_jump(&self, scene: &mut Scene, widgets: &mut Widgets) -> Result<(), WidgetError> {
        if let (Some(jump), Some(calendar)) = (self.jump, &self.calendar) {
            widgets.edit_text(scene, jump, Edit::ReplaceAll(&month_text(calendar.shown)))?;
        }
        Ok(())
    }

    fn sync_calendar(
        &mut self,
        scene: &mut Scene,
        widgets: &mut Widgets,
    ) -> Result<(), WidgetError> {
        let Some(calendar) = &mut self.calendar else {
            return Ok(());
        };
        calendar.sync_grid(
            scene,
            widgets,
            Some(calendar.value),
            |date| self.limits.date(date),
            |month| self.limits.month(month),
        )
    }

    fn validate(&self, scene: &mut Scene, widgets: &mut Widgets) -> Result<(), WidgetError> {
        let valid_date = self.date.is_none() || self.read_date(widgets).is_some();
        let valid_time = self.time.is_none() || self.read_time(widgets).is_some();
        let valid_jump = self.jump.is_none() || self.read_jump(widgets).is_some();
        widgets.perform(
            scene,
            self.apply.id,
            ControlAction::SetEnabled(valid_date && valid_time),
        )?;
        if let Some(go) = self.go {
            widgets.perform(scene, go.id, ControlAction::SetEnabled(valid_jump))?;
        }
        let status = if !valid_date {
            "Choose an allowed date (YYYY-MM-DD)"
        } else if !valid_time {
            "Enter an allowed time (HH:MM)"
        } else if !valid_jump {
            "Browse a month within limits (YYYY-MM)"
        } else {
            "Apply to save · Escape cancels"
        };
        widgets.set_label(scene, self.status, status.into())
    }

    pub(super) fn sync(
        &mut self,
        scene: &mut Scene,
        widgets: &mut Widgets,
    ) -> Result<(), WidgetError> {
        let (date, time) = civil_parts(self.saved).expect("civil picker value");
        if let (Some(date), Some(node)) = (date, self.date) {
            widgets.edit_text(scene, node, Edit::ReplaceAll(&span::day_text(date)))?;
        }
        if let (Some(time), Some(node)) = (time, self.time) {
            widgets.edit_text(scene, node, Edit::ReplaceAll(&time_text(time)))?;
        }
        self.update_jump(scene, widgets)?;
        for node in self.fields() {
            if let Some(field) = widgets.text_field_mut(node) {
                field.forget_history();
            }
        }
        self.sync_calendar(scene, widgets)?;
        self.validate(scene, widgets)
    }

    fn edit(
        &mut self,
        scene: &mut Scene,
        widgets: &mut Widgets,
        part: Part,
        change: ControlChange,
    ) -> Result<Option<bool>, WidgetError> {
        if self.composing(widgets) {
            return Ok(None);
        }
        match (part, change) {
            (Part::Apply, ControlChange::Activated) => {
                let Some(value) = self.draft(widgets) else {
                    return Ok(None);
                };
                let changed = self.saved != value;
                self.reset(value)?;
                self.sync(scene, widgets)?;
                return Ok(Some(changed));
            }
            (Part::Cancel, ControlChange::Activated) => {
                self.reset(self.saved)?;
                self.sync(scene, widgets)?;
                return Ok(Some(false));
            }
            (Part::CivilJump, ControlChange::Activated) => {
                if let Some(month) = self.read_jump(widgets)
                    && let Some(calendar) = &mut self.calendar
                {
                    calendar.shown = month;
                    self.update_jump(scene, widgets)?;
                }
            }
            (Part::Month(delta), ControlChange::Activated) => {
                if let Some(calendar) = &mut self.calendar
                    && let Some(month) = calendar
                        .shown
                        .checked_add_months(delta)
                        .filter(|&month| self.limits.month(month))
                {
                    calendar.shown = month;
                    self.update_jump(scene, widgets)?;
                }
            }
            (Part::Day(index), ControlChange::Selected { .. } | ControlChange::Activated) => {
                if let (Some(calendar), Some(field)) = (&mut self.calendar, self.date)
                    && let Some(date) = calendar.shown.cells(calendar.week_start)[index]
                        .filter(|&date| self.limits.date(date))
                {
                    calendar.value = date;
                    widgets.edit_text(scene, field, Edit::ReplaceAll(&span::day_text(date)))?;
                }
            }
            _ => return Ok(None),
        }
        self.sync_calendar(scene, widgets)?;
        self.validate(scene, widgets)?;
        Ok(None)
    }
}

impl Builder<'_> {
    fn exact_civil_field(
        &mut self,
        label: &str,
        initial: String,
        submit: Control,
    ) -> Result<(NodeId, [LayoutNode<'static>; 2]), WidgetError> {
        let (caption, name) = self.label(label, 112, 26)?;
        self.widgets
            .set_text_role(self.scene, caption, TextRole::Hint)?;
        let field = TextField::new(
            TextOptions {
                max_document_bytes: 32,
                ..Default::default()
            },
            initial,
        )
        .map_err(WidgetError::Text)?;
        let (node, leaf) = self.leaf(Widget::TextField(Box::new(field)), 120, 26)?;
        self.widgets.label_field(self.scene, node, Some(caption))?;
        self.widgets
            .bind_text_submit(self.scene, node, Some(submit.id))?;
        self.parts.push((node, Part::CivilField));
        Ok((node, [name, leaf]))
    }

    fn civil_input(
        &mut self,
        saved: PickerValue,
        week: Weekday,
        limits: Limits,
        apply: Control,
    ) -> Result<Mounted, WidgetError> {
        let (date, time) = civil_parts(saved).expect("civil picker value");
        let (go, browse) = if date.is_some() {
            let (go, leaf) = self.control(Part::CivilJump, "Go", button(), 42, 26)?;
            (Some(go), Some(leaf))
        } else {
            (None, None)
        };
        let date = date
            .map(|date| {
                self.exact_civil_field("Date YYYY-MM-DD", span::day_text(date), apply)
                    .map(|field| (date, field))
            })
            .transpose()?;
        let time = time
            .map(|time| self.exact_civil_field("Time HH:MM", time_text(time), apply))
            .transpose()?;
        let jump = date
            .as_ref()
            .zip(go)
            .map(|((date, _), go)| {
                self.exact_civil_field("Browse YYYY-MM", month_text(date.month()), go)
            })
            .transpose()?;
        let calendar = date
            .as_ref()
            .map(|(date, _)| self.calendar(*date, week))
            .transpose()?;
        let mut rows = Vec::new();
        let (calendar_state, chrome) = calendar
            .map_or((None, None), |Calendar { state, nav, cells }| {
                (Some(state), Some((nav, cells)))
            });
        let make_row = |fields| LayoutNode::Strip {
            axis: StripAxis::Horizontal,
            stretch_child: 1,
            children: fields,
            gap: 2,
        };
        if let Some((_, (_, fields))) = &date {
            rows.push(make_row(fields));
        }
        if let Some((_, fields)) = &time {
            rows.push(make_row(fields));
        }
        let mut browse_fields = None;
        let jump = jump.map(|(id, [label, field])| {
            browse_fields = Some([label, field, browse.expect("month jump button")]);
            id
        });
        if let Some(browse) = &browse_fields {
            rows.push(make_row(browse));
        }
        if let Some((nav, cells)) = &chrome {
            rows.extend(calendar_rows(nav, cells));
        }
        let (status, hint) = self.label("", 280, 22)?;
        self.widgets
            .set_text_role(self.scene, status, TextRole::Hint)?;
        rows.push(hint);
        let guards: Vec<_> = self
            .parts
            .iter()
            .filter_map(|&(node, _)| self.widgets.control_parts(node).map(|parts| parts.0))
            .collect();
        let value = Civil {
            saved,
            calendar: calendar_state,
            limits,
            date: date.as_ref().map(|(_, (node, _))| *node),
            time: time.as_ref().map(|(node, _)| *node),
            jump,
            apply,
            go,
            status,
        };
        for node in value.fields() {
            self.widgets
                .set_text_action_guards(self.scene, node, &guards)?;
        }
        self.measure(
            Model::Civil(Box::new(value)),
            &LayoutNode::Column {
                children: &rows,
                gap: 2,
            },
        )
    }
}

impl Widgets {
    /// Mount a Date, Time, or DateTime picker with editable civil fields and limits.
    pub fn mount_civil_picker(
        &mut self,
        scene: &mut Scene,
        parent: Option<NodeId>,
        label: &str,
        spec: PickerSpec<'_>,
        limits: CivilLimits<'_>,
    ) -> Result<Picker, WidgetError> {
        let (saved, week) = match spec {
            PickerSpec::Date { value, week_start } => (PickerValue::Date(value), week_start),
            PickerSpec::Time(time) => (PickerValue::Time(time), Weekday::Monday),
            PickerSpec::DateTime {
                date,
                time,
                week_start,
            } => (PickerValue::DateTime { date, time }, week_start),
            _ => return Err(WidgetError::InvalidPicker),
        };
        let limits = Limits::new(limits, saved)?;
        self.mount_anchored_picker(
            scene,
            parent,
            label,
            popover::PopupOptions {
                footer: true,
                saved_time: None,
                minimum_width: 190,
            },
            |widgets, scene, clip, footer| {
                let [apply, _] = footer.ok_or(WidgetError::InvalidPicker)?;
                widgets.mount_picker_body(scene, Some(clip), footer, |builder| {
                    builder.civil_input(saved, week, limits, apply)
                })
            },
        )
    }

    pub(super) fn civil_popup_event(
        &mut self,
        scene: &mut Scene,
        editor: NodeId,
        part: Part,
        change: ControlChange,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        let Some(mut picker) = self.pickers.remove(&editor) else {
            return Ok(None);
        };
        let result = if picker.live(scene, editor)
            && let Model::Civil(value) = &mut picker.model
        {
            value
                .edit(scene, self, part, change)
                .map(|result| result.map(|changed| (changed, value.saved)))
        } else {
            Ok(None)
        };
        self.pickers.insert(editor, picker);
        let Some((changed, saved)) = result? else {
            return Ok(None);
        };
        let entry = self.picker_popover(editor).expect("civil popup");
        let (popup, trigger) = (entry.popup, entry.trigger);
        self.sync_picker_popup_label(scene, editor)?;
        self.close_overlay(scene, popup)?;
        let change = match saved {
            PickerValue::Date(date) => PickerChange::Date(date),
            PickerValue::Time(time) => PickerChange::Time(time),
            PickerValue::DateTime { date, time } => PickerChange::DateTime { date, time },
            _ => unreachable!(),
        };
        Ok(changed.then_some(WidgetMessage::PickerChanged {
            node: trigger,
            change,
        }))
    }

    pub(super) fn dismiss_civil(
        &mut self,
        scene: &mut Scene,
        editor: NodeId,
        escape: bool,
    ) -> Result<(), WidgetError> {
        if let Some(Mounted {
            model: Model::Civil(value),
            ..
        }) = self.pickers.get(&editor)
            && value.composing(self)
        {
            if escape {
                return Ok(());
            }
            let fields: Vec<_> = value.fields().collect();
            for node in fields {
                if let Some(field) = self.text_field_mut(node) {
                    field.cancel();
                }
            }
        }
        self.civil_popup_event(scene, editor, Part::Cancel, ControlChange::Activated)?;
        Ok(())
    }

    pub(in crate::widgets) fn civil_field_edited(
        &mut self,
        scene: &mut Scene,
        field: NodeId,
    ) -> bool {
        let Some(&(editor, Part::CivilField)) = self.picker_parts.get(&field) else {
            return false;
        };
        let Some(mut picker) = self.pickers.remove(&editor) else {
            return true;
        };
        if let Model::Civil(value) = &mut picker.model
            && !value.composing(self)
        {
            if Some(field) == value.date
                && let Some(date) = value.read_date(self)
                && let Some(calendar) = &mut value.calendar
            {
                let changed_month = calendar.shown != date.month();
                calendar.value = date;
                calendar.shown = date.month();
                if changed_month {
                    let _ = value.update_jump(scene, self);
                }
                let _ = value.sync_calendar(scene, self);
            }
            let _ = value.validate(scene, self);
        }
        self.pickers.insert(editor, picker);
        true
    }
}

#[cfg(test)]
#[test]
fn opening_civil_picker_keeps_disallowed_calendar_cells_disabled() {
    let mut scene = Scene::new(RectPx {
        left: 0,
        top: 0,
        right: 450,
        bottom: 440,
    })
    .unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let month = CivilMonth::new(2026, 12).unwrap();
    let date = |day| CivilDate::new(month, day).unwrap();
    let picker = widgets
        .mount_civil_picker(
            &mut scene,
            None,
            "Schedule",
            PickerSpec::Date {
                value: date(15),
                week_start: Weekday::Monday,
            },
            CivilLimits {
                dates: Some(DateSpan {
                    start: date(14),
                    end: date(18),
                }),
                disabled_dates: &[date(16)],
                ..CivilLimits::default()
            },
        )
        .unwrap();
    scene
        .set_bounds(
            picker.node,
            RectPx {
                left: 10,
                top: 10,
                right: 180,
                bottom: 41,
            },
        )
        .unwrap();
    let event = widgets.activate(&mut scene, picker.node).unwrap().unwrap();
    widgets.control_message(&mut scene, event).unwrap();
    assert!(scene.modal_root().is_some());

    let editor = widgets.picker_editor(picker.node);
    let Model::Civil(civil) = &widgets.pickers.get(&editor).unwrap().model else {
        panic!("civil picker missing")
    };
    let grid = civil.calendar.as_ref().unwrap();
    for (cell, day) in grid.days.iter().zip(month.cells(Weekday::Monday)) {
        let Some(day) = day else { continue };
        assert_eq!(
            widgets.enabled(cell.node).is_some(),
            (14..=18).contains(&day.day()) && day.day() != 16,
            "day {}",
            day.day()
        );
    }
    assert!(
        grid.navigation
            .iter()
            .all(|control| widgets.enabled(control.node).is_none())
    );
}
