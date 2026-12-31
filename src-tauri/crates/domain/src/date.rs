use chrono::{Datelike, Duration, Months, NaiveDate};
use serde::{Deserialize, Serialize};

#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Day(NaiveDate);

impl Day {
    pub const MIN: Self = Self(NaiveDate::MIN);
    pub const MAX: Self = Self(NaiveDate::MAX);

    pub fn from_ymd(year: i32, month: u32, day: u32) -> Option<Self> {
        NaiveDate::from_ymd_opt(year, month, day).map(Self)
    }

    pub fn parse_strict(text: &str) -> Option<Self> {
        let day = Self::parse_lenient(text)?;
        (text.len() == 10 && day.to_iso() == text).then_some(day)
    }

    /// Older saves can omit the padding. Some package fields also check the byte length separately.
    pub fn parse_lenient(text: &str) -> Option<Self> {
        NaiveDate::parse_from_str(text, "%Y-%m-%d").ok().map(Self)
    }

    pub fn to_iso(self) -> String {
        self.0.to_string()
    }

    pub fn year(self) -> i32 {
        self.0.year()
    }

    pub fn month(self) -> u32 {
        self.0.month()
    }

    pub fn day(self) -> u32 {
        self.0.day()
    }

    pub fn day_of_year(self) -> u32 {
        self.0.ordinal()
    }

    /// Training schedules count Monday as zero.
    pub fn weekday_from_monday(self) -> u32 {
        self.0.weekday().num_days_from_monday()
    }

    /// The ISO week year and week number belong together across New Year.
    pub fn iso_week(self) -> (i32, u32) {
        let week = self.0.iso_week();
        (week.year(), week.week())
    }

    pub fn with_year(self, year: i32) -> Option<Self> {
        self.0.with_year(year).map(Self)
    }

    pub fn days_since(self, other: Self) -> i64 {
        (self.0 - other.0).num_days()
    }

    pub fn checked_add_days(self, days: i64) -> Option<Self> {
        self.0
            .checked_add_signed(Duration::try_days(days)?)
            .map(Self)
    }

    pub fn checked_add_weeks(self, weeks: i64) -> Option<Self> {
        self.checked_add_days(weeks.checked_mul(7)?)
    }

    pub fn checked_add_months(self, months: i32) -> Option<Self> {
        let span = Months::new(months.unsigned_abs());
        if months < 0 {
            self.0.checked_sub_months(span)
        } else {
            self.0.checked_add_months(span)
        }
        .map(Self)
    }

    pub fn next_day(self) -> Option<Self> {
        self.0.succ_opt().map(Self)
    }

    pub fn previous_day(self) -> Option<Self> {
        self.0.pred_opt().map(Self)
    }
}

// Step 5 removes these conversions once all callers use the game types.
impl From<NaiveDate> for Day {
    fn from(day: NaiveDate) -> Self {
        Self(day)
    }
}

impl From<Day> for NaiveDate {
    fn from(day: Day) -> Self {
        day.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> Day {
        Day::parse_strict(text).unwrap()
    }

    /// Given a real calendar day, when stored and read back, then all three fields keep their values.
    #[test]
    fn a_day_round_trips_as_padded_text() {
        for (year, month, date, text) in [
            (0, 1, 1, "0000-01-01"),
            (1969, 12, 31, "1969-12-31"),
            (2000, 2, 29, "2000-02-29"),
        ] {
            let value = Day::from_ymd(year, month, date).unwrap();
            assert_eq!(value.to_iso(), text);
            assert_eq!(day(text), value);
            assert_eq!(
                (value.year(), value.month(), value.day()),
                (year, month, date)
            );
            let json = format!(r#""{text}""#);
            assert_eq!(serde_json::to_string(&value).unwrap(), json);
            assert_eq!(serde_json::from_str::<Day>(&json).unwrap(), value);
            assert_eq!(Day::from(NaiveDate::from(value)), value);
        }
    }

    /// Given old date spellings, when read, then only the lenient reader accepts them.
    #[test]
    fn strict_dates_require_the_exact_spelling() {
        for (text, canonical) in [
            ("2026-7-1", "2026-07-01"),
            ("2026- 7-01", "2026-07-01"),
            (" 2026-7-01", "2026-07-01"),
            ("-001-07-01", "-0001-07-01"),
            ("-0001-07-01", "-0001-07-01"),
        ] {
            assert_eq!(Day::parse_strict(text), None, "{text}");
            assert_eq!(Day::parse_lenient(text).unwrap().to_iso(), canonical);
        }
    }

    /// Given impossible dates or extra text, when read either way, then no day is returned.
    #[test]
    fn both_readers_reject_bad_dates() {
        for text in [
            "",
            "bad",
            "1900-02-29",
            "2026-13-01",
            "2026-07-01T00:00:00Z",
        ] {
            assert_eq!(Day::parse_strict(text), None, "{text}");
            assert_eq!(Day::parse_lenient(text), None, "{text}");
        }
        assert_eq!(Day::from_ymd(2025, 2, 29), None);
    }

    /// Given days near New Year, when grouped by week, then Monday starts at zero in the ISO week year.
    #[test]
    fn the_iso_week_has_its_own_year() {
        for (text, weekday, week, ordinal) in [
            ("2019-12-30", 0, (2020, 1), 364),
            ("2020-12-31", 3, (2020, 53), 366),
            ("2021-01-03", 6, (2020, 53), 3),
            ("2021-01-04", 0, (2021, 1), 4),
        ] {
            let date = day(text);
            assert_eq!(date.weekday_from_monday(), weekday, "{text}");
            assert_eq!(date.iso_week(), week, "{text}");
            assert_eq!(date.day_of_year(), ordinal, "{text}");
        }
    }

    /// Given consecutive days across a boundary, when stepping either way, then they stay one day apart.
    #[test]
    fn neighbouring_days_cross_year_ends_and_leap_days() {
        for (before, after) in [
            ("1969-12-31", "1970-01-01"),
            ("2024-02-28", "2024-02-29"),
            ("2024-02-29", "2024-03-01"),
        ] {
            let (first, last) = (day(before), day(after));
            assert!(first < last);
            assert_eq!(first.next_day(), Some(last));
            assert_eq!(last.previous_day(), Some(first));
            assert_eq!(last.days_since(first), 1);
            assert_eq!(first.days_since(last), -1);
        }
    }

    /// Given a span across leap day, when shifted in either direction, then each week counts seven days.
    #[test]
    fn signed_weeks_and_days_cover_the_same_span() {
        for (weeks, end) in [(-2, "2024-02-16"), (0, "2024-03-01"), (2, "2024-03-15")] {
            let start = day("2024-03-01");
            assert_eq!(start.checked_add_weeks(weeks), Some(day(end)));
            assert_eq!(start.checked_add_days(weeks * 7), Some(day(end)));
        }
    }

    /// Given a late day of the month, when shifted by months, then only a shorter month clips the day.
    #[test]
    fn months_clamp_to_the_last_available_day() {
        for (start, months, end) in [
            ("2024-01-31", 1, "2024-02-29"),
            ("2024-03-31", -1, "2024-02-29"),
            ("2024-02-29", 12, "2025-02-28"),
            ("2024-01-31", 2, "2024-03-31"),
        ] {
            assert_eq!(day(start).checked_add_months(months), Some(day(end)));
        }
    }

    /// Given leap day, when replacing only its year, then it must exist in the target year.
    #[test]
    fn replacing_the_year_never_moves_a_birthday() {
        let leap = day("2024-02-29");
        assert_eq!(leap.with_year(2025), None);
        assert_eq!(leap.with_year(2028), Some(day("2028-02-29")));
    }

    /// Given a calendar limit or an oversized span, when stepping beyond it, then checked shifts fail.
    #[test]
    fn checked_shifts_never_wrap() {
        assert_eq!(Day::MIN.previous_day(), None);
        assert_eq!(Day::MAX.next_day(), None);
        assert_eq!(Day::MAX.checked_add_days(1), None);
        assert_eq!(Day::MIN.checked_add_days(i64::MIN), None);
        assert_eq!(Day::MAX.checked_add_weeks(i64::MAX), None);
        assert_eq!(Day::MIN.checked_add_months(i32::MIN), None);
    }
}
