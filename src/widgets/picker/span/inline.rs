//! Inline range selection on the shared retained month grid.
use super::*;

pub(in crate::widgets::picker) struct RangeLimits {
    min: Option<CivilDate>,
    max: Option<CivilDate>,
    dates: Vec<CivilDate>,
    weekdays: u8,
}

impl RangeLimits {
    pub(in crate::widgets::picker) fn new(
        min: Option<CivilDate>,
        max: Option<CivilDate>,
        disabled_dates: &[CivilDate],
        disabled_weekdays: &[Weekday],
    ) -> Self {
        let mut dates = disabled_dates.to_vec();
        dates.sort_unstable();
        dates.dedup();
        Self {
            min,
            max,
            dates,
            weekdays: disabled_weekdays
                .iter()
                .fold(0, |mask, &day| mask | (1 << day as u8)),
        }
    }

    fn in_bounds(&self, day: CivilDate) -> bool {
        self.min.is_none_or(|min| min <= day) && self.max.is_none_or(|max| day <= max)
    }

    fn allows(&self, day: CivilDate) -> bool {
        self.in_bounds(day)
            && self.weekdays & (1 << day.weekday_index()) == 0
            && self.dates.binary_search(&day).is_err()
    }

    fn clamp_month(&self, mut month: CivilMonth) -> CivilMonth {
        if let Some(min) = self.min {
            month = month.max(min.month());
        }
        if let Some(max) = self.max {
            month = month.min(max.month());
        }
        month
    }

    fn validate(&self, value: Option<DateSpan>) -> Result<(), WidgetError> {
        if self.min.zip(self.max).is_some_and(|(min, max)| min > max)
            || value.is_some_and(|span| {
                span.start > span.end || !self.allows(span.start) || !self.allows(span.end)
            })
        {
            return Err(WidgetError::InvalidPicker);
        }
        Ok(())
    }
}

pub(in crate::widgets::picker) struct InlineRange {
    pub(in crate::widgets::picker) calendar: Date,
    initial_month: CivilMonth,
    limits: RangeLimits,
    selected: Option<DateSpan>,
    anchor: Option<CivilDate>,
    cursor: Option<CivilDate>,
}

impl InlineRange {
    pub(in crate::widgets::picker) fn value(&self) -> Option<DateSpan> {
        self.selected
    }

    pub(in crate::widgets::picker) fn pending(&self) -> bool {
        self.anchor.is_some()
    }

    pub(in crate::widgets::picker) fn reset(
        &mut self,
        widgets: &mut Widgets,
        value: Option<DateSpan>,
    ) -> Result<(), WidgetError> {
        self.limits.validate(value)?;
        self.show_month(
            widgets,
            value.map_or(self.initial_month, |span| span.start.month()),
        )?;
        self.selected = value;
        self.anchor = None;
        self.cursor = None;
        Ok(())
    }

    fn show_month(&mut self, _widgets: &mut Widgets, month: CivilMonth) -> Result<(), WidgetError> {
        if self.calendar.shown != month {
            #[cfg(feature = "accessibility")]
            _widgets
                .renew_accessible_identities(self.calendar.days.iter().map(|cell| cell.node))?;
            self.calendar.shown = month;
        }
        Ok(())
    }

    fn day(&self, index: usize) -> Option<CivilDate> {
        self.calendar.shown.cells(self.calendar.week_start)[index]
    }

    pub(in crate::widgets::picker) fn highlighted(
        &self,
        index: usize,
        hovered: Option<usize>,
    ) -> bool {
        let span = self.anchor.map_or(self.selected, |anchor| {
            let end = hovered
                .and_then(|i| self.day(i))
                .filter(|&day| self.limits.allows(day))
                .or(self.cursor)
                .unwrap_or(anchor);
            Some(DateSpan::between(anchor, end))
        });
        span.zip(self.day(index))
            .is_some_and(|(span, day)| span.contains(day))
    }

    pub(in crate::widgets::picker) fn edit(
        &mut self,
        widgets: &mut Widgets,
        part: Part,
        change: ControlChange,
    ) -> Result<Option<DateSpan>, WidgetError> {
        Ok(match (part, change) {
            (Part::Day(index), ControlChange::Activated | ControlChange::Selected { .. }) => {
                let Some(day) = self.day(index).filter(|&day| self.limits.allows(day)) else {
                    return Ok(None);
                };
                self.cursor = None;
                let Some(span) = choose_endpoint(&mut self.anchor, day) else {
                    return Ok(None);
                };
                (self.selected.replace(span) != Some(span)).then_some(span)
            }
            (Part::Month(delta), ControlChange::Activated) => {
                if let Some(month) = self.calendar.shown.checked_add_months(delta) {
                    self.show_month(widgets, self.limits.clamp_month(month))?;
                    self.cursor = None;
                }
                None
            }
            (Part::Cancel, ControlChange::Activated) => {
                self.anchor = None;
                self.cursor = None;
                None
            }
            _ => None,
        })
    }

    pub(in crate::widgets::picker) fn sync(
        &mut self,
        scene: &mut Scene,
        widgets: &mut Widgets,
    ) -> Result<(), WidgetError> {
        self.calendar.sync_grid(
            scene,
            widgets,
            self.anchor.or(self.selected.map(|span| span.start)),
            |day| self.limits.allows(day),
            |month| self.limits.clamp_month(month) == month,
        )?;
        self.invalidate_days(scene);
        Ok(())
    }

    fn invalidate_days(&self, scene: &mut Scene) {
        for cell in &self.calendar.days {
            scene.invalidate_content(cell.node);
        }
    }
}

impl Builder<'_> {
    pub(in crate::widgets::picker) fn calendar_range(
        &mut self,
        value: Option<DateSpan>,
        initial_month: CivilMonth,
        week_start: Weekday,
        limits: RangeLimits,
    ) -> Result<Mounted, WidgetError> {
        limits.validate(value)?;
        let initial_month = limits.clamp_month(initial_month);
        let start = value.map_or_else(
            || CivilDate::new(initial_month, 1).expect("every civil month has a first day"),
            |span| span.start,
        );
        let Calendar {
            state: calendar,
            nav,
            cells,
        } = self.calendar(start, week_start)?;
        self.measure(
            Model::CalendarRange(Box::new(InlineRange {
                calendar,
                initial_month,
                limits,
                selected: value,
                anchor: None,
                cursor: None,
            })),
            &LayoutNode::Strip {
                axis: StripAxis::Vertical,
                children: &calendar_rows(&nav, &cells),
                gap: GAP,
                stretch_child: 1,
            },
        )
    }
}

impl Widgets {
    #[cfg(feature = "accessibility")]
    pub(in crate::widgets) fn calendar_range_accessible_value(
        &self,
        node: NodeId,
    ) -> Option<String> {
        let Model::CalendarRange(range) = &self.pickers.get(&node)?.model else {
            return None;
        };
        Some(
            range
                .value()
                .map_or_else(|| "No range selected".into(), DateSpan::label),
        )
    }

    pub(in crate::widgets) fn inline_range_day(&self, scene: &Scene, node: NodeId) -> bool {
        let Some(&(editor, Part::Day(_))) = self.picker_parts.get(&node) else {
            return false;
        };
        self.pickers.get(&editor).is_some_and(|picker| {
            matches!(picker.model, Model::CalendarRange(_)) && picker.live(scene, editor)
        })
    }

    pub(in crate::widgets) fn invalidate_range_hover(
        &self,
        scene: &mut Scene,
        old: Option<NodeId>,
        new: Option<NodeId>,
    ) {
        let day_owner = |node| match self.picker_parts.get(&node?) {
            Some(&(editor, Part::Day(_))) => Some(editor),
            _ => None,
        };
        let (old, new) = (day_owner(old), day_owner(new));
        for editor in old.into_iter().chain(new.filter(|_| new != old)) {
            if let Some(Mounted {
                model: Model::CalendarRange(range),
                ..
            }) = self.pickers.get(&editor)
                && range.pending()
            {
                range.invalidate_days(scene);
            }
        }
    }

    pub(in crate::widgets) fn inline_range_move_day(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        key: Key,
    ) -> Result<bool, WidgetError> {
        if !self.inline_range_day(scene, node) {
            return Ok(false);
        }
        let delta = match key {
            Key::Left => -1,
            Key::Right => 1,
            Key::Up => -7,
            Key::Down => 7,
            _ => return Ok(false),
        };
        let Some(&(editor, Part::Day(index))) = self.picker_parts.get(&node) else {
            unreachable!()
        };
        let mut picker = self.pickers.remove(&editor).expect("live inline calendar");
        let Model::CalendarRange(range) = &mut picker.model else {
            unreachable!()
        };
        let result: Result<_, WidgetError> = (|| {
            let Some(day) = range.day(index) else {
                return Ok(None);
            };
            let next = std::iter::successors(day.checked_add_days(delta), |day| {
                day.checked_add_days(delta)
            })
            .take_while(|&day| range.limits.in_bounds(day))
            .find(|&day| range.limits.allows(day));
            let Some(next) = next else { return Ok(None) };
            let month = next.month();
            let index = month
                .cells(range.calendar.week_start)
                .iter()
                .position(|day| *day == Some(next))
                .expect("date is in its own month");
            let target = range.calendar.days[index].node;
            // Check where the new day will appear before rebinding. Its slot may
            // be hidden this month, but its bounds and ancestor clip will not change.
            let clip = if month == range.calendar.shown {
                scene.widget_clip(target)
            } else {
                scene
                    .widget_clip(editor)
                    .zip(scene.widget_bounds(target))
                    .and_then(|(clip, bounds)| clip.intersect(bounds))
            };
            if clip.is_none()
                || scene
                    .modal_root()
                    .is_some_and(|root| !scene.in_subtree(root, target))
            {
                return Ok(None);
            }
            range.show_month(self, month)?;
            range.cursor = range.anchor.map(|_| next);
            range.sync(scene, self)?;
            Ok(Some(target))
        })();
        self.pickers.insert(editor, picker);
        self.set_key_press(scene, None);
        if let Some(next) = result? {
            self.focus_widget(scene, Some(next))?;
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests;
