//! Calendar values for date/time controls. Civil wall time, not a UTC instant.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CivilError {
    DateOutOfRange,
    TimeOutOfRange,
}

impl fmt::Display for CivilError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DateOutOfRange => f.write_str("invalid proleptic Gregorian date"),
            Self::TimeOutOfRange => f.write_str("invalid civil time"),
        }
    }
}

impl std::error::Error for CivilError {}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weekday {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

/// A Gregorian month independent of time zone. Years 1 through 9999 inclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct CivilMonth {
    year: u16,
    month: u8,
}

impl CivilMonth {
    pub fn new(year: u16, month: u8) -> Result<Self, CivilError> {
        if (1..=9999).contains(&year) && (1..=12).contains(&month) {
            Ok(Self { year, month })
        } else {
            Err(CivilError::DateOutOfRange)
        }
    }

    pub const fn year(self) -> u16 {
        self.year
    }
    pub const fn month(self) -> u8 {
        self.month
    }

    pub fn days(self) -> u8 {
        match self.month {
            2 if self.year.is_multiple_of(4)
                && (!self.year.is_multiple_of(100) || self.year.is_multiple_of(400)) =>
            {
                29
            }
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    }

    pub fn checked_add_months(self, delta: i32) -> Option<Self> {
        let index = i32::from(self.year - 1) * 12 + i32::from(self.month - 1);
        let next = index.checked_add(delta)?;
        if !(0..9999 * 12).contains(&next) {
            return None;
        }
        Self::new((next / 12 + 1) as u16, (next % 12 + 1) as u8).ok()
    }

    /// Six rows, seven columns, in the caller's weekday order. Empty cells are `None`.
    pub fn cells(self, week_start: Weekday) -> [Option<CivilDate>; 42] {
        let first = usize::from((self.first_weekday() + 7 - week_start as u8) % 7);
        let mut cells = [None; 42];
        for day in 1..=self.days() {
            cells[first + usize::from(day - 1)] = Some(CivilDate { month: self, day });
        }
        cells
    }

    fn first_weekday(self) -> u8 {
        let year = u32::from(self.year - 1);
        let mut prior_days = year * 365 + year / 4 - year / 100 + year / 400;
        for month in 1..self.month {
            prior_days += u32::from(Self { month, ..self }.days());
        }
        // 0001-01-01 was Monday in the proleptic Gregorian calendar.
        (prior_days % 7) as u8
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct CivilDate {
    month: CivilMonth,
    day: u8,
}

impl CivilDate {
    pub fn new(month: CivilMonth, day: u8) -> Result<Self, CivilError> {
        if (1..=month.days()).contains(&day) {
            Ok(Self { month, day })
        } else {
            Err(CivilError::DateOutOfRange)
        }
    }

    pub const fn month(self) -> CivilMonth {
        self.month
    }
    pub const fn day(self) -> u8 {
        self.day
    }

    pub(super) fn weekday_index(self) -> u8 {
        (self.month.first_weekday() + self.day - 1) % 7
    }

    pub(super) fn checked_add_days(self, delta: i8) -> Option<Self> {
        let mut month = self.month;
        let mut day = i16::from(self.day) + i16::from(delta);
        while day < 1 {
            month = month.checked_add_months(-1)?;
            day += i16::from(month.days());
        }
        while day > i16::from(month.days()) {
            day -= i16::from(month.days());
            month = month.checked_add_months(1)?;
        }
        Some(Self {
            month,
            day: day as u8,
        })
    }

    /// Move to another month, clamping the day (for example March 31 → February 28).
    pub fn with_month(self, month: CivilMonth) -> Self {
        Self {
            month,
            day: self.day.min(month.days()),
        }
    }
}

/// A 24-hour clock value with minute precision. No leap seconds or DST rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct CivilTime {
    hour: u8,
    minute: u8,
}

impl CivilTime {
    pub fn new(hour: u8, minute: u8) -> Result<Self, CivilError> {
        if hour < 24 && minute < 60 {
            Ok(Self { hour, minute })
        } else {
            Err(CivilError::TimeOutOfRange)
        }
    }

    pub const fn hour(self) -> u8 {
        self.hour
    }
    pub const fn minute(self) -> u8 {
        self.minute
    }

    /// Shift the clock and return the signed number of days crossed separately.
    pub fn add_minutes(self, delta: i32) -> (i32, Self) {
        let sum = i64::from(self.hour) * 60 + i64::from(self.minute) + i64::from(delta);
        let index = sum.rem_euclid(1440);
        (
            sum.div_euclid(1440) as i32,
            Self {
                hour: (index / 60) as u8,
                minute: (index % 60) as u8,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leap_centuries_and_year_rollover_are_checked() {
        assert_eq!(CivilMonth::new(0, 1), Err(CivilError::DateOutOfRange));
        assert_eq!(CivilMonth::new(2025, 13), Err(CivilError::DateOutOfRange));
        let feb = |year| CivilMonth::new(year, 2).unwrap();
        assert!(CivilDate::new(feb(1900), 29).is_err());
        assert!(CivilDate::new(feb(2000), 29).is_ok());
        let dec = CivilMonth::new(2025, 12).unwrap();
        let jan = dec.checked_add_months(1).unwrap();
        assert_eq!(jan, CivilMonth::new(2026, 1).unwrap());
        assert_eq!(jan.checked_add_months(-1), Some(dec));
        assert!(jan.checked_add_months(i32::MAX).is_none());
        assert!(
            CivilMonth::new(1, 1)
                .unwrap()
                .checked_add_months(-1)
                .is_none()
        );
        assert!(
            CivilMonth::new(9999, 12)
                .unwrap()
                .checked_add_months(1)
                .is_none()
        );
        assert_eq!(
            CivilDate::new(dec, 31).unwrap().with_month(feb(2024)).day(),
            29
        );
    }

    #[test]
    fn month_grid_respects_week_start_and_sixth_row() {
        let aug = CivilMonth::new(2020, 8).unwrap(); // Saturday; 31 days.
        let monday = aug.cells(Weekday::Monday);
        assert!(monday[..5].iter().all(Option::is_none));
        assert_eq!(monday[5].unwrap().day(), 1);
        assert_eq!(monday[35].unwrap().day(), 31);
        assert!(monday[36..].iter().all(Option::is_none));
        assert_eq!(aug.cells(Weekday::Sunday)[6].unwrap().day(), 1);
        let first = CivilMonth::new(1, 1).unwrap();
        assert_eq!(first.cells(Weekday::Monday)[0].unwrap().day(), 1);
    }

    #[test]
    fn civil_time_wraps_in_both_directions() {
        let time = |hour, minute| CivilTime::new(hour, minute).unwrap();
        assert_eq!(CivilTime::new(24, 0), Err(CivilError::TimeOutOfRange));
        assert_eq!(CivilTime::new(4, 60), Err(CivilError::TimeOutOfRange));
        assert_eq!(time(23, 59).add_minutes(1), (1, time(0, 0)));
        assert_eq!(time(0, 0).add_minutes(-1), (-1, time(23, 59)));
        for delta in [i32::MIN, -1500, -1, 0, 1, 1500, i32::MAX] {
            let (days, shifted) = time(12, 30).add_minutes(delta);
            let total = i64::from(days) * 1440
                + i64::from(shifted.hour()) * 60
                + i64::from(shifted.minute());
            assert_eq!(total, 750 + i64::from(delta));
        }
    }
}
