//! Inclusive date ranges and civil period values, using the shared picker transaction.
use super::*;

mod inline;
pub(super) use inline::{InlineRange, RangeLimits};

/// An inclusive range of civil dates. Pickers reject a start after the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DateSpan {
    pub start: CivilDate,
    pub end: CivilDate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CivilPeriod {
    Month(CivilMonth),
    Year(u16),
    Quarter { year: u16, quarter: u8 },
    IsoWeek { year: u16, week: u8 },
}

impl CivilPeriod {
    fn year(self) -> u16 {
        match self {
            Self::Month(month) => month.year(),
            Self::Year(year) | Self::Quarter { year, .. } | Self::IsoWeek { year, .. } => year,
        }
    }

    fn position(self) -> u8 {
        match self {
            Self::Month(month) => month.month(),
            Self::Year(_) => 0,
            Self::Quarter { quarter, .. } => quarter,
            Self::IsoWeek { week, .. } => week,
        }
    }

    fn count(self) -> u8 {
        match self {
            Self::Month(_) => 12,
            Self::Year(_) => 0,
            Self::Quarter { .. } => 4,
            Self::IsoWeek { year, .. } => iso_week_count(year),
        }
    }

    pub(super) fn valid(self) -> bool {
        (1..=9999).contains(&self.year())
            && (self.count() == 0 || (1..=self.count()).contains(&self.position()))
    }

    fn at(self, year: u16, position: u8) -> Self {
        match self {
            Self::Month(_) => {
                Self::Month(CivilMonth::new(year, position.clamp(1, 12)).expect("civil year"))
            }
            Self::Year(_) => Self::Year(year),
            Self::Quarter { .. } => Self::Quarter {
                year,
                quarter: position.clamp(1, 4),
            },
            Self::IsoWeek { .. } => Self::IsoWeek {
                year,
                week: position.clamp(1, iso_week_count(year)),
            },
        }
    }

    pub(super) fn label(self) -> String {
        match self {
            Self::Month(month) => format!("{:04}-{:02}", month.year(), month.month()),
            Self::Year(year) => format!("{year:04}"),
            Self::Quarter { year, quarter } => format!("{year:04}-Q{quarter}"),
            Self::IsoWeek { year, week } => format!("{year:04}-W{week:02}"),
        }
    }
}

fn iso_week_count(year: u16) -> u8 {
    let Ok(jan) = CivilMonth::new(year, 1) else {
        return 52;
    };
    let first = jan
        .cells(Weekday::Monday)
        .iter()
        .position(Option::is_some)
        .expect("January starts this week");
    let leap = CivilMonth::new(year, 2).expect("civil year").days() == 29;
    if first == 3 || (first == 2 && leap) {
        53
    } else {
        52
    }
}

pub(super) fn day_text(date: CivilDate) -> String {
    format!(
        "{:04}-{:02}-{:02}",
        date.month().year(),
        date.month().month(),
        date.day()
    )
}

impl DateSpan {
    fn between(a: CivilDate, b: CivilDate) -> Self {
        Self {
            start: a.min(b),
            end: a.max(b),
        }
    }

    fn contains(self, day: CivilDate) -> bool {
        self.start <= day && day <= self.end
    }

    pub(super) fn label(self) -> String {
        format!("{} – {}", day_text(self.start), day_text(self.end))
    }

    pub(super) fn valid(self, min: Option<CivilDate>, max: Option<CivilDate>) -> bool {
        self.start <= self.end
            && min.is_none_or(|min| min <= self.start)
            && max.is_none_or(|max| self.end <= max)
    }
}

fn choose_endpoint(anchor: &mut Option<CivilDate>, day: CivilDate) -> Option<DateSpan> {
    if let Some(first) = anchor.take() {
        Some(DateSpan::between(first, day))
    } else {
        *anchor = Some(day);
        None
    }
}

#[cfg(feature = "text-widgets")]
pub(super) fn parse_date(value: &str) -> Option<CivilDate> {
    let value = value.trim();
    let (year, rest) = value.split_once('-')?;
    let (month, day) = rest.split_once('-')?;
    for (part, len) in [(year, 4), (month, 2), (day, 2)] {
        if part.len() != len || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
    }
    CivilDate::new(
        CivilMonth::new(year.parse().ok()?, month.parse().ok()?).ok()?,
        day.parse().ok()?,
    )
    .ok()
}

pub(super) struct DateRange {
    pub(super) saved: DateSpan,
    pub(super) draft: DateSpan,
    pub(super) calendar: Date,
    min: Option<CivilDate>,
    max: Option<CivilDate>,
    anchor: Option<CivilDate>,
    status: NodeId,
    apply: ControlId,
    #[cfg(feature = "text-widgets")]
    pub(super) inputs: [NodeId; 2],
}

impl DateRange {
    fn contains(&self, date: CivilDate) -> bool {
        self.min.is_none_or(|min| min <= date) && self.max.is_none_or(|max| date <= max)
    }

    pub(super) fn reset(&mut self, span: DateSpan) -> Result<(), WidgetError> {
        if !span.valid(self.min, self.max) {
            return Err(WidgetError::InvalidPicker);
        }
        self.saved = span;
        self.restore();
        Ok(())
    }

    fn restore(&mut self) {
        self.draft = self.saved;
        self.calendar.value = self.saved.start;
        self.calendar.shown = self.saved.start.month();
        self.anchor = None;
    }

    #[cfg(feature = "text-widgets")]
    pub(super) fn composing(&self, widgets: &Widgets) -> bool {
        self.inputs
            .iter()
            .any(|&node| widgets.text_field(node).is_some_and(TextField::composing))
    }

    fn typed(&self, _widgets: &Widgets) -> Option<DateSpan> {
        #[cfg(feature = "text-widgets")]
        {
            let [start, end] = self.inputs;
            let span = DateSpan {
                start: parse_date(_widgets.text_editor(start)?.text())?,
                end: parse_date(_widgets.text_editor(end)?.text())?,
            };
            span.valid(self.min, self.max).then_some(span)
        }
        #[cfg(not(feature = "text-widgets"))]
        Some(self.draft)
    }

    pub(super) fn sync(
        &mut self,
        scene: &mut Scene,
        widgets: &mut Widgets,
        _replace: bool,
    ) -> Result<(), WidgetError> {
        let (min, max) = (self.min, self.max);
        self.calendar.sync_grid(
            scene,
            widgets,
            Some(self.calendar.value),
            |date| min.is_none_or(|min| min <= date) && max.is_none_or(|max| date <= max),
            |month| {
                min.is_none_or(|min| min.month() <= month)
                    && max.is_none_or(|max| month <= max.month())
            },
        )?;
        for cell in &self.calendar.days {
            scene.invalidate_content(cell.node);
        }
        #[cfg(feature = "text-widgets")]
        if _replace {
            use crate::text::Edit;
            for (node, date) in self
                .inputs
                .into_iter()
                .zip([self.draft.start, self.draft.end])
            {
                let value = day_text(date);
                if widgets
                    .text_editor(node)
                    .is_some_and(|field| field.text() != value)
                {
                    widgets.edit_text(scene, node, Edit::ReplaceAll(&value))?;
                }
            }
        }
        let valid = self.typed(widgets).is_some();
        widgets.perform(scene, self.apply, ControlAction::SetEnabled(valid))?;
        let text = if !valid {
            "Use ordered dates within bounds".into()
        } else if self.anchor.is_some() {
            format!("Choose end · {}", day_text(self.draft.start))
        } else {
            format!("Choose start · {}", self.draft.label())
        };
        widgets.set_label(scene, self.status, text)
    }
}

pub(super) struct Period {
    pub(super) saved: CivilPeriod,
    draft: CivilPeriod,
    pub(super) year: Control,
    list: Option<NodeId>,
}

impl Period {
    pub(super) fn selected_row(&self) -> Option<(NodeId, RowKey)> {
        Some((self.list?, RowKey(self.draft.position().into())))
    }
    pub(super) fn reset(&mut self, value: CivilPeriod) -> Result<(), WidgetError> {
        if !value.valid() || std::mem::discriminant(&self.saved) != std::mem::discriminant(&value) {
            return Err(WidgetError::InvalidPicker);
        }
        self.saved = value;
        self.draft = value;
        Ok(())
    }

    pub(super) fn sync(&self, scene: &mut Scene, widgets: &mut Widgets) -> Result<(), WidgetError> {
        widgets.perform(
            scene,
            self.year.id,
            ControlAction::SetValue(i32::from(self.draft.year())),
        )?;
        if let Some(list) = self.list {
            let rows = (1..=self.draft.count())
                .map(|i| {
                    let label = match self.draft {
                        CivilPeriod::Month(_) => [
                            "January",
                            "February",
                            "March",
                            "April",
                            "May",
                            "June",
                            "July",
                            "August",
                            "September",
                            "October",
                            "November",
                            "December",
                        ][usize::from(i - 1)]
                        .into(),
                        CivilPeriod::Quarter { .. } => format!("Quarter {i}"),
                        CivilPeriod::IsoWeek { .. } => format!("ISO week {i:02}"),
                        CivilPeriod::Year(_) => unreachable!(),
                    };
                    ListRow::item(RowKey(i.into()), label)
                })
                .collect();
            widgets.replace_list_rows(scene, list, rows)?;
            widgets.set_list_selection_keys(
                scene,
                list,
                &[RowKey(self.draft.position().into())],
            )?;
        }
        Ok(())
    }
}

impl Builder<'_> {
    pub(super) fn date_range(
        &mut self,
        saved: DateSpan,
        min: Option<CivilDate>,
        max: Option<CivilDate>,
        week_start: Weekday,
    ) -> Result<Mounted, WidgetError> {
        let Calendar {
            state: calendar,
            nav,
            cells,
        } = self.calendar(saved.start, week_start)?;
        let (status, help) = self.label("", 280, 23)?;
        let mut rows = Vec::from(calendar_rows(&nav, &cells));
        let apply = self
            .parts
            .iter()
            .find_map(|&(node, part)| {
                if matches!(part, Part::Apply) {
                    self.widgets.control_parts(node).map(|parts| parts.0)
                } else {
                    None
                }
            })
            .ok_or(WidgetError::InvalidPicker)?;
        #[cfg(feature = "text-widgets")]
        let (inputs, date_rows) = self.range_fields(saved)?;
        #[cfg(feature = "text-widgets")]
        rows.extend(date_rows.iter().map(|fields| LayoutNode::Strip {
            axis: StripAxis::Horizontal,
            children: fields,
            gap: GAP,
            stretch_child: 1,
        }));
        rows.push(help);
        self.measure(
            Model::Range(Box::new(DateRange {
                saved,
                draft: saved,
                calendar,
                min,
                max,
                anchor: None,
                status,
                apply,
                #[cfg(feature = "text-widgets")]
                inputs,
            })),
            &LayoutNode::Column {
                children: &rows,
                gap: GAP,
            },
        )
    }

    #[cfg(feature = "text-widgets")]
    fn range_fields(
        &mut self,
        value: DateSpan,
    ) -> Result<([NodeId; 2], [[LayoutNode<'static>; 2]; 2]), WidgetError> {
        let mut field = |date, label| {
            let (caption, caption_leaf) = self.label(label, 52, 27)?;
            let editor = TextField::new(
                crate::text::TextOptions {
                    max_document_bytes: 32,
                    ..Default::default()
                },
                day_text(date),
            )
            .map_err(WidgetError::Text)?;
            let (node, leaf) = self.leaf(Widget::TextField(Box::new(editor)), 190, 27)?;
            self.widgets.label_field(self.scene, node, Some(caption))?;
            self.parts.push((node, Part::RangeField));
            Ok::<_, WidgetError>((node, [caption_leaf, leaf]))
        };
        let (start, row1) = field(value.start, "Start")?;
        let (end, row2) = field(value.end, "End")?;
        let guards: Vec<_> = self
            .parts
            .iter()
            .filter_map(|&(node, _)| self.widgets.control_parts(node).map(|parts| parts.0))
            .collect();
        for node in [start, end] {
            self.widgets
                .set_text_action_guards(self.scene, node, &guards)?;
        }
        Ok(([start, end], [row1, row2]))
    }

    pub(super) fn period(&mut self, value: CivilPeriod) -> Result<Mounted, WidgetError> {
        let (year, leaf) = self.control(
            Part::PeriodYear,
            "Year",
            ControlKind::Stepper(SteppedValue {
                min: 1,
                max: 9999,
                step: 1,
                value: i32::from(value.year()),
            }),
            214,
            29,
        )?;
        let mut rows = vec![leaf];
        let list = if value.count() == 0 {
            None
        } else {
            let (list, leaf) = self.leaf(
                Widget::List(List::from_rows(24, Vec::new())?.with_ax_click_activation()),
                214,
                144,
            )?;
            self.parts.push((list, Part::PeriodList));
            rows.push(leaf);
            Some(list)
        };
        self.measure(
            Model::Period(Period {
                saved: value,
                draft: value,
                year,
                list,
            }),
            &LayoutNode::Column {
                children: &rows,
                gap: GAP,
            },
        )
    }
}

impl Widgets {
    pub(super) fn span_event(
        &mut self,
        scene: &mut Scene,
        editor: NodeId,
        trigger: NodeId,
        popup: NodeId,
        part: Part,
        change: ControlChange,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        let mut picker = self
            .pickers
            .remove(&editor)
            .ok_or(WidgetError::InvalidPicker)?;
        let result = (|| {
            let action = matches!(change, ControlChange::Activated)
                && matches!(part, Part::Apply | Part::Cancel);
            match &mut picker.model {
                Model::Range(range) => {
                    #[cfg(feature = "text-widgets")]
                    if range.composing(self) {
                        return Ok((false, None));
                    }
                    if action && matches!(part, Part::Apply) && range.typed(self).is_none() {
                        return Ok((false, None));
                    }
                    let saved = range.saved;
                    let mut reset_fields = false;
                    match (part, change) {
                        (
                            Part::Day(index),
                            ControlChange::Activated | ControlChange::Selected { .. },
                        ) => {
                            if let Some(day) = range.calendar.shown.cells(range.calendar.week_start)
                                [index]
                                .filter(|&date| range.contains(date))
                            {
                                range.calendar.value = day;
                                range.draft = choose_endpoint(&mut range.anchor, day)
                                    .unwrap_or_else(|| DateSpan::between(day, day));
                                reset_fields = true;
                            }
                        }
                        (Part::Apply, ControlChange::Activated) => {
                            range.saved = range.typed(self).ok_or(WidgetError::InvalidPicker)?;
                            range.restore();
                            reset_fields = true;
                        }
                        (Part::Cancel, ControlChange::Activated) => {
                            range.restore();
                            reset_fields = true;
                        }
                        _ => {
                            range.calendar.edit(part, change);
                        }
                    }
                    range.sync(scene, self, reset_fields)?;
                    Ok((
                        action,
                        (saved != range.saved).then_some(PickerChange::DateRange(range.saved)),
                    ))
                }
                Model::Period(period) => {
                    let saved = period.saved;
                    match (part, change) {
                        (Part::PeriodYear, ControlChange::Value(year)) => {
                            period.draft = period
                                .draft
                                .at(year.clamp(1, 9999) as u16, period.draft.position())
                        }
                        (Part::Apply, ControlChange::Activated) => period.saved = period.draft,
                        (Part::Cancel, ControlChange::Activated) => period.draft = period.saved,
                        _ => {}
                    }
                    period.sync(scene, self)?;
                    Ok((
                        action,
                        (saved != period.saved).then_some(PickerChange::Period(period.saved)),
                    ))
                }
                _ => Err(WidgetError::InvalidPicker),
            }
        })();
        self.pickers.insert(editor, picker);
        let (close, change) = result?;
        if close {
            self.sync_picker_popup_label(scene, editor)?;
            self.close_overlay(scene, popup)?;
        }
        Ok(change.map(|change| WidgetMessage::PickerChanged {
            node: trigger,
            change,
        }))
    }

    pub(super) fn period_list_message(
        &mut self,
        scene: &mut Scene,
        editor: NodeId,
        node: NodeId,
        row: RowIndex,
    ) {
        if self
            .picker_popover(editor)
            .is_none_or(|popover| scene.modal_root() != Some(popover.popup))
        {
            return;
        }
        let Some(key) = self
            .list_row_key(node, row)
            .and_then(|key| u8::try_from(key.0).ok())
        else {
            return;
        };
        if let Some(Mounted {
            model: Model::Period(period),
            ..
        }) = self.pickers.get_mut(&editor)
        {
            period.draft = period.draft.at(period.draft.year(), key);
        }
    }

    #[cfg(feature = "text-widgets")]
    pub(in crate::widgets) fn refresh_range_field(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
    ) -> bool {
        let Some(&(editor, Part::RangeField)) = self.picker_parts.get(&node) else {
            return false;
        };
        if let Some(mut picker) = self.pickers.remove(&editor) {
            if let Model::Range(range) = &mut picker.model
                && !range.composing(self)
            {
                if let Some(value) = range.typed(self) {
                    range.draft = value;
                    range.anchor = None;
                    range.calendar.value = value.start;
                    range.calendar.shown = value.start.month();
                }
                let _ = range.sync(scene, self, false);
            }
            self.pickers.insert(editor, picker);
        }
        true
    }

    pub(in crate::widgets) fn picker_range_day(&self, node: NodeId) -> bool {
        let Some(&(editor, Part::Day(index))) = self.picker_parts.get(&node) else {
            return false;
        };
        match self.pickers.get(&editor).map(|picker| &picker.model) {
            Some(Model::Range(range)) => range.calendar.shown.cells(range.calendar.week_start)
                [index]
                .is_some_and(|date| range.draft.contains(date)),
            Some(Model::CalendarRange(range)) => {
                let hovered = self.hovered_control.and_then(|node| {
                    let &(owner, Part::Day(index)) = self.picker_parts.get(&node)? else {
                        return None;
                    };
                    (owner == editor).then_some(index)
                });
                range.highlighted(index, hovered)
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_week_53_and_year_changes_follow_the_gregorian_calendar() {
        let week = CivilPeriod::IsoWeek {
            year: 2020,
            week: 53,
        };
        assert!(week.valid());
        assert!(
            !CivilPeriod::IsoWeek {
                year: 2021,
                week: 53
            }
            .valid()
        );
        assert_eq!(
            week.at(2021, 53),
            CivilPeriod::IsoWeek {
                year: 2021,
                week: 52
            }
        );
        assert!(
            CivilPeriod::IsoWeek {
                year: 2015,
                week: 53
            }
            .valid()
        );
        assert!(
            !CivilPeriod::Quarter {
                year: 9999,
                quarter: 5
            }
            .valid()
        );
        assert!(!CivilPeriod::Year(0).valid());
    }

    #[cfg(feature = "text-widgets")]
    #[test]
    fn exact_dates_require_a_real_gregorian_day_and_ascii_padded_segments() {
        assert_eq!(parse_date("2024-02-29").unwrap().day(), 29);
        for invalid in [
            "2026-02-29",
            "2026-2-01",
            "2026-02-1",
            "2026-02-+1",
            "0000-12-25",
            "２０２６-02-01",
        ] {
            assert!(parse_date(invalid).is_none(), "{invalid}");
        }
    }
}
