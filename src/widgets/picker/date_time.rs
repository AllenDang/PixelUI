//! Combined civil date and time editor. Only the whole pair is committed.
use super::*;

pub(super) struct DateTime {
    pub(super) calendar: Date,
    pub(super) time: CivilTime,
    pub(super) saved: (CivilDate, CivilTime),
    hours: NodeId,
    minutes: NodeId,
}

impl DateTime {
    pub(super) fn reset(&mut self, date: CivilDate, time: CivilTime) {
        self.calendar.value = date;
        self.calendar.shown = date.month();
        self.time = time;
        self.saved = (date, time);
    }

    pub(super) fn sync(
        &mut self,
        scene: &mut Scene,
        widgets: &mut Widgets,
    ) -> Result<(), WidgetError> {
        self.calendar.sync(scene, widgets)?;
        for (node, key) in self.time_columns() {
            widgets.set_list_selection_keys(scene, node, &[key])?;
        }
        Ok(())
    }

    pub(super) fn time_columns(&self) -> [(NodeId, RowKey); 2] {
        [
            (self.hours, RowKey(self.time.hour().into())),
            (self.minutes, RowKey(self.time.minute().into())),
        ]
    }
}

impl Builder<'_> {
    pub(super) fn date_time(
        &mut self,
        date: CivilDate,
        time: CivilTime,
        week_start: Weekday,
    ) -> Result<Mounted, WidgetError> {
        let Calendar {
            state: calendar,
            nav,
            cells,
        } = self.calendar(date, week_start)?;
        let date_rows = calendar_rows(&nav, &cells);
        let (_, hour_heading) = self.label("Hour", 58, 23)?;
        let (_, minute_heading) = self.label("Min", 58, 23)?;
        let (hours, hour_list) = self.time_column("Hours", Part::HourList, 24)?;
        let (minutes, minute_list) = self.time_column("Minutes", Part::MinuteList, 60)?;
        // This is one surface: month heading and time headings share the top row,
        // the compact digital columns align with the calendar below, and the
        // owner's fixed footer applies both values.
        let hours = (hours, [hour_heading, hour_list]);
        let minutes = (minutes, [minute_heading, minute_list]);
        let clock = [
            LayoutNode::Strip {
                axis: StripAxis::Vertical,
                stretch_child: 1,
                children: &hours.1,
                gap: 2,
            },
            LayoutNode::Strip {
                axis: StripAxis::Vertical,
                stretch_child: 1,
                children: &minutes.1,
                gap: 2,
            },
        ];
        self.measure(
            Model::DateTime(DateTime {
                calendar,
                time,
                saved: (date, time),
                hours: hours.0,
                minutes: minutes.0,
            }),
            &LayoutNode::Row {
                children: &[
                    LayoutNode::Column {
                        children: &date_rows,
                        gap: GAP,
                    },
                    LayoutNode::Row {
                        children: &clock,
                        gap: 3,
                    },
                ],
                gap: 8,
            },
        )
    }

    fn time_column(
        &mut self,
        _name: &str,
        part: Part,
        count: u8,
    ) -> Result<(NodeId, LayoutNode<'static>), WidgetError> {
        let rows = (0..count)
            .map(|value| ListRow::item(RowKey(value.into()), format!("{value:02}")))
            .collect();
        let list = List::from_rows(22, rows)?.with_ax_click_activation();
        let (node, leaf) = self.leaf(Widget::List(list), 58, 168)?;
        #[cfg(feature = "accessibility")]
        self.widgets
            .set_accessible_name(self.scene, node, _name.into())?;
        self.parts.push((node, part));
        Ok((node, leaf))
    }
}

impl Widgets {
    pub(in crate::widgets) fn picker_list_message(
        &mut self,
        scene: &mut Scene,
        message: Option<WidgetMessage>,
    ) -> Option<WidgetMessage> {
        let (node, row) = match message {
            Some(
                WidgetMessage::ListSelected { node, row }
                | WidgetMessage::ListActivated { node, row },
            ) => (node, row),
            _ => return message,
        };
        if let Some(&(editor, Part::PeriodList)) = self.picker_parts.get(&node) {
            self.period_list_message(scene, editor, node, row);
            return None;
        }
        #[cfg(feature = "text-widgets")]
        if let Some(&(editor, part @ (Part::FontFamily | Part::FontFace))) =
            self.picker_parts.get(&node)
        {
            self.font_list_event(scene, editor, node, row, part);
            return None;
        }
        let Some(&(editor, part @ (Part::HourList | Part::MinuteList))) =
            self.picker_parts.get(&node)
        else {
            return message;
        };
        let value = u8::try_from(self.list_row_key(node, row)?.0).ok()?;
        let picker = self.pickers.get_mut(&editor)?;
        if !picker.live(scene, editor)
            || picker
                .popover
                .as_ref()
                .is_none_or(|entry| scene.modal_root() != Some(entry.popup))
        {
            return None;
        }
        let Model::DateTime(state) = &mut picker.model else {
            return None;
        };
        let new = if matches!(part, Part::HourList) {
            CivilTime::new(value, state.time.minute())
        } else {
            CivilTime::new(state.time.hour(), value)
        };
        if let Ok(time) = new {
            state.time = time;
        }
        None // Draft values never escape as standalone list/time events.
    }
}
