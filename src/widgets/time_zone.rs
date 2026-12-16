//! Opt-in IANA region selection. Existing date/time pickers remain civil.
use super::*;
use jiff::tz::{AmbiguousOffset, TimeZone};

/// UTC instants in Unix seconds. Gaps have no instant; folds have two.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LocalTimeResolution {
    Unique(i64),
    Gap,
    Fold { earlier: i64, later: i64 },
}

/// Version of the bundled IANA database used for both search and resolution.
pub fn time_zone_data_version() -> &'static str {
    jiff_tzdb::VERSION.expect("the bundled TZDB is versioned")
}

/// Resolve a wall-clock value in an IANA zone; never assume a fold or shift a gap.
/// None denotes an unknown zone or a value outside the data engine's civil bounds.
pub fn resolve_local_time(
    zone: &str,
    date: CivilDate,
    time: CivilTime,
) -> Option<LocalTimeResolution> {
    let (name, data) = jiff_tzdb::get(zone)?;
    let tz = TimeZone::tzif(name, data).ok()?;
    let date = jiff::civil::DateTime::new(
        date.month().year().try_into().ok()?,
        date.month().month() as i8,
        date.day() as i8,
        time.hour() as i8,
        time.minute() as i8,
        0,
        0,
    )
    .ok()?;
    let local = tz.to_ambiguous_timestamp(date);
    match local.offset() {
        AmbiguousOffset::Gap { .. } => Some(LocalTimeResolution::Gap),
        AmbiguousOffset::Fold { .. } => Some(LocalTimeResolution::Fold {
            earlier: local.earlier().ok()?.as_second(),
            later: local.later().ok()?.as_second(),
        }),
        AmbiguousOffset::Unambiguous { .. } => Some(LocalTimeResolution::Unique(
            local.unambiguous().ok()?.as_second(),
        )),
    }
}

impl Widgets {
    /// Mount a searchable region selector. Save the IANA name, never the row key.
    pub fn mount_time_zone_picker(
        &mut self,
        scene: &mut Scene,
        parent: Option<NodeId>,
        label: &str,
        initial: Option<&str>,
    ) -> Result<Picker, WidgetError> {
        let options: Vec<_> = jiff_tzdb::available()
            .enumerate()
            .map(|(index, name)| SelectOption {
                key: RowKey(index as u64),
                label: name.into(),
            })
            .collect();
        let mut selected = Vec::new();
        if let Some(initial) = initial {
            let (canonical_case, _) = jiff_tzdb::get(initial).ok_or(WidgetError::InvalidPicker)?;
            selected.push(
                options
                    .iter()
                    .find(|entry| entry.label == canonical_case)
                    .ok_or(WidgetError::InvalidPicker)?
                    .key,
            );
        }
        let picker = self.mount_select(
            scene,
            parent,
            SelectSpec {
                label: label.into(),
                options,
                mode: ListSelectionMode::Single,
                selected,
            },
        )?;
        self.selects
            .get_mut(&picker.node)
            .expect("just mounted time zone selector")
            .time_zone = true;
        Ok(picker)
    }

    /// Read the IANA name on `SelectChanged`. Not an offset or system setting.
    pub fn time_zone_value(&self, scene: &Scene, node: NodeId) -> Option<&'static str> {
        if !self.selects.get(&node)?.time_zone {
            return None;
        }
        let index = self.select_keys(scene, node)?.first()?.0;
        jiff_tzdb::available().nth(usize::try_from(index).ok()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_versioned_region_rules_with_explicit_gap_and_fold() {
        assert_eq!(time_zone_data_version(), "2026e");
        let t = CivilTime::new(1, 30).unwrap();
        let date = |month, day| CivilDate::new(CivilMonth::new(2026, month).unwrap(), day).unwrap();
        assert_eq!(
            resolve_local_time("Europe/London", date(3, 29), t),
            Some(LocalTimeResolution::Gap)
        );
        let Some(LocalTimeResolution::Fold { earlier, later }) =
            resolve_local_time("Europe/London", date(10, 25), t)
        else {
            panic!("expected fold");
        };
        assert_eq!(later - earlier, 3600);
        assert!(matches!(
            resolve_local_time("Asia/Tokyo", date(10, 25), t),
            Some(LocalTimeResolution::Unique(_))
        ));
        assert_eq!(resolve_local_time("GMT+09:00", date(10, 25), t), None);
        let half_hour_fold = resolve_local_time(
            "Australia/Lord_Howe",
            date(4, 5),
            CivilTime::new(1, 45).unwrap(),
        );
        assert!(
            matches!(half_hour_fold, Some(LocalTimeResolution::Fold { earlier, later }) if later - earlier == 1800)
        );
    }
}
