use jiff::civil::{self, Date, DateTime, Time};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Span, Timestamp};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use std::fmt;
use std::str::FromStr;
use std::time::SystemTime;

/// A day of the calendar, which runs from the year -9999 to the year 9999.
#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Day(Date);

impl Day {
    pub const MIN: Self = Self(Date::MIN);
    pub const MAX: Self = Self(Date::MAX);
    pub const UNIX_EPOCH: Self = Self(civil::date(1970, 1, 1));

    pub fn from_ymd(year: i32, month: u32, day: u32) -> Option<Self> {
        let year = i16::try_from(year).ok()?;
        let month = i8::try_from(month).ok()?;
        let day = i8::try_from(day).ok()?;
        Date::new(year, month, day).ok().map(Self)
    }

    /// The day on the computer's own calendar, which can be a day off the UTC one. The caller reads
    /// the clock.
    pub fn in_local_time(time: SystemTime) -> Self {
        Self(TimeZone::system().to_datetime(instant_of(time)).date())
    }

    /// The day `text` names, only when it is spelled exactly as [`Self::to_iso`] would spell it.
    pub fn parse_strict(text: &str) -> Option<Self> {
        let day = Self::parse_lenient(text)?;
        (text.len() == 10 && day.to_iso() == text).then_some(day)
    }

    /// Older saves can omit the padding. Some package fields also check the byte length separately.
    pub fn parse_lenient(text: &str) -> Option<Self> {
        let mut text = Reader(text);
        let day = text.loose_day()?;
        text.is_finished().then_some(day)
    }

    /// A rumour belongs to the day at the place it was written, even across UTC midnight.
    pub fn parse_in_own_offset(text: &str) -> Option<Self> {
        let (local, _) = parse_timestamp(text)?;
        Some(Self(local.date()))
    }

    pub fn to_iso(self) -> String {
        self.to_string()
    }

    pub fn to_english_padded(self) -> String {
        let width = self.year_width();
        format!("{} {:0width$}", self.0.strftime("%d %B"), self.year())
    }

    pub fn file_stamp(self) -> String {
        let width = self.year_width();
        format!("{:0width$}{}", self.year(), self.0.strftime("%m%d"))
    }

    /// A year before zero needs room for its minus sign beside the four digits.
    fn year_width(self) -> usize {
        if self.year() < 0 { 5 } else { 4 }
    }

    pub fn year(self) -> i32 {
        self.0.year().into()
    }

    pub fn month(self) -> u32 {
        self.0.month() as u32
    }

    pub fn day(self) -> u32 {
        self.0.day() as u32
    }

    pub fn day_of_year(self) -> u32 {
        self.0.day_of_year() as u32
    }

    /// Training schedules count Monday as zero.
    pub fn weekday_from_monday(self) -> u32 {
        self.0.weekday().to_monday_zero_offset() as u32
    }

    /// The ISO week year and week number belong together across New Year.
    pub fn iso_week(self) -> (i32, u32) {
        let week = self.0.iso_week_date();
        (week.year().into(), week.week() as u32)
    }

    pub fn with_year(self, year: i32) -> Option<Self> {
        Self::from_ymd(year, self.month(), self.day())
    }

    pub fn days_since(self, other: Self) -> i64 {
        whole_days(self.0.duration_since(other.0))
    }

    /// Fixed schedules have always panicked on overflow. Searches use checked_add_days instead.
    pub fn add_days(self, days: i64) -> Self {
        Self(self.0 + Span::new().days(days))
    }

    pub fn checked_add_days(self, days: i64) -> Option<Self> {
        let span = Span::new().try_days(days).ok()?;
        self.0.checked_add(span).ok().map(Self)
    }

    pub fn checked_add_weeks(self, weeks: i64) -> Option<Self> {
        self.checked_add_days(weeks.checked_mul(7)?)
    }

    /// The same day of another month, or that month's last day when it is shorter.
    pub fn checked_add_months(self, months: i32) -> Option<Self> {
        let span = Span::new().try_months(months).ok()?;
        self.0.checked_add(span).ok().map(Self)
    }

    pub fn next_day(self) -> Option<Self> {
        self.0.tomorrow().ok().map(Self)
    }

    pub fn previous_day(self) -> Option<Self> {
        self.0.yesterday().ok().map(Self)
    }

    pub fn midnight(self) -> Moment {
        Moment(self.0.at(0, 0, 0, 0))
    }

    pub fn noon(self) -> Moment {
        Moment(self.0.at(12, 0, 0, 0))
    }
}

/// Reads as [`Day::to_iso`], for logs and failed checks.
impl fmt::Display for Day {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let width = self.year_width();
        write!(
            f,
            "{:0width$}-{:02}-{:02}",
            self.year(),
            self.month(),
            self.day()
        )
    }
}

impl Serialize for Day {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Day {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse_lenient(&text).ok_or_else(|| de::Error::custom("invalid date"))
    }
}

/// A date and time in UTC. Not the library's own timestamp: that one ends 26 hours before the
/// calendar does, so the last day would have no noon.
#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Moment(DateTime);

impl FromStr for Moment {
    type Err = &'static str;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse_rfc3339(text).ok_or("invalid timestamp")
    }
}

impl Serialize for Moment {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_rfc3339_z())
    }
}

impl<'de> Deserialize<'de> for Moment {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(de::Error::custom)
    }
}

impl Moment {
    pub fn parse_rfc3339(text: &str) -> Option<Self> {
        let (local, offset) = parse_timestamp(text)?;
        local.checked_sub(offset).ok().map(Self)
    }

    /// Save metadata, news and mail use +00:00. Some lookups compare the exact text.
    pub fn to_rfc3339_offset(self) -> String {
        self.to_rfc3339("+00:00")
    }

    /// Clock JSON uses Z.
    pub fn to_rfc3339_z(self) -> String {
        self.to_rfc3339("Z")
    }

    /// The fraction takes 3, 6 or 9 digits, the fewest that lose nothing. Stored text has always
    /// had that form.
    fn to_rfc3339(self, utc: &str) -> String {
        let nanoseconds = self.0.subsec_nanosecond();
        let fraction = if nanoseconds == 0 {
            String::new()
        } else if nanoseconds % 1_000_000 == 0 {
            format!(".{:03}", nanoseconds / 1_000_000)
        } else if nanoseconds % 1_000 == 0 {
            format!(".{:06}", nanoseconds / 1_000)
        } else {
            format!(".{nanoseconds:09}")
        };
        let time = self.0.strftime("%H:%M:%S");
        format!("{}T{time}{fraction}{utc}", self.day())
    }

    pub fn day(self) -> Day {
        Day(self.0.date())
    }

    pub fn with_year(self, year: i32) -> Option<Self> {
        self.day().with_year(year).map(|day| self.on_day(day))
    }

    pub fn file_stamp_minutes(self) -> String {
        format!("{}-{}", self.day().file_stamp(), self.0.strftime("%H%M"))
    }

    pub fn file_stamp_seconds(self) -> String {
        format!("{}_{}", self.day().file_stamp(), self.0.strftime("%H%M%S"))
    }

    pub fn file_stamp_millis(self) -> String {
        let time = self.0.strftime("%H%M%S%.3f");
        format!("{}T{time}Z", self.day().file_stamp())
    }

    /// Snapshots are pruned by name, so the order of the names is the order they were taken in.
    pub fn file_stamp_snapshot(self) -> String {
        let time = self.0.strftime("%H%M%S%.3f");
        format!("{}-{time}", self.day().file_stamp())
    }

    /// The second the moment falls in, so a fraction before 1970 belongs to the earlier second.
    pub fn unix_seconds(self) -> i64 {
        let since_epoch = self.0.duration_since(Day::UNIX_EPOCH.midnight().0);
        since_epoch.as_secs() - i64::from(since_epoch.subsec_nanos() < 0)
    }

    /// The same time of day on `day`.
    pub fn on_day(self, day: Day) -> Self {
        Self(day.0.to_datetime(self.0.time()))
    }

    /// Panics on overflow, as advancing the game clock always has.
    pub fn add_days(self, days: i64) -> Self {
        Self(self.0 + Span::new().days(days))
    }

    /// Full 24-hour spans since `other`. The part of a day left over is dropped, on either side of zero.
    pub fn whole_days_since(self, other: Self) -> i64 {
        whole_days(self.0.duration_since(other.0))
    }
}

/// The computer's time, for saves and reports. The caller reads it (`SystemTime::now()`), so this
/// crate never does. The game clock can be years away from it.
impl From<SystemTime> for Moment {
    fn from(time: SystemTime) -> Self {
        Self(TimeZone::UTC.to_datetime(instant_of(time)))
    }
}

/// Panics past the end of the calendar, as reading the computer's clock always has.
#[expect(
    clippy::expect_used,
    reason = "a computer's clock never reads past the year 9999, and `From` cannot return an error"
)]
fn instant_of(time: SystemTime) -> Timestamp {
    Timestamp::try_from(time).expect("the computer's clock is inside the calendar")
}

fn whole_days(duration: SignedDuration) -> i64 {
    duration.as_hours() / 24
}

/// The date and time as written, and the offset from UTC it was written in. Read here and not by the
/// library, which would also take a time zone name, an offset without a colon or no seconds.
fn parse_timestamp(text: &str) -> Option<(DateTime, SignedDuration)> {
    let mut text = Reader(text);
    let day = text.padded_day()?;
    text.take(&['T', 't', ' '])?;
    let time = text.time()?;
    let offset = text.offset()?;
    text.is_finished()
        .then_some((day.0.to_datetime(time), offset))
}

/// What is left of a text that is read from its start.
struct Reader<'a>(&'a str);

impl Reader<'_> {
    fn is_finished(&self) -> bool {
        self.0.is_empty()
    }

    fn take(&mut self, allowed: &[char]) -> Option<char> {
        let next = self
            .0
            .chars()
            .next()
            .filter(|next| allowed.contains(next))?;
        self.0 = &self.0[next.len_utf8()..];
        Some(next)
    }

    /// The digits that come next, up to `most` of them.
    fn digits(&mut self, most: usize) -> &str {
        let count = self
            .0
            .bytes()
            .take(most)
            .take_while(u8::is_ascii_digit)
            .count();
        let (digits, rest) = self.0.split_at(count);
        self.0 = rest;
        digits
    }

    fn padded<N: FromStr>(&mut self, length: usize) -> Option<N> {
        let digits = self.digits(length);
        if digits.len() < length {
            return None;
        }
        digits.parse().ok()
    }

    fn padded_day(&mut self) -> Option<Day> {
        let year = self.padded(4)?;
        self.take(&['-'])?;
        let month = self.padded(2)?;
        self.take(&['-'])?;
        let day = self.padded(2)?;
        Day::from_ymd(year, month, day)
    }

    /// Blanks may come before each number, and a year with a sign may have any number of digits.
    fn loose_day(&mut self) -> Option<Day> {
        self.skip_blanks();
        let sign = self.take(&['+', '-']);
        let longest = if sign.is_some() { usize::MAX } else { 4 };
        let digits: i32 = self.digits(longest).parse().ok()?;
        let year = if sign == Some('-') { -digits } else { digits };
        self.take(&['-'])?;
        self.skip_blanks();
        let month = self.digits(2).parse().ok()?;
        self.take(&['-'])?;
        self.skip_blanks();
        let day = self.digits(2).parse().ok()?;
        Day::from_ymd(year, month, day)
    }

    fn skip_blanks(&mut self) {
        self.0 = self.0.trim_start();
    }

    fn time(&mut self) -> Option<Time> {
        let hour = self.padded(2)?;
        self.take(&[':'])?;
        let minute = self.padded(2)?;
        self.take(&[':'])?;
        let second: i8 = self.padded(2)?;
        let nanosecond = match self.take(&['.']) {
            Some(_) => self.fraction()?,
            None => 0,
        };
        // The calendar has no leap seconds, so one reads as the second before it.
        let second = if second == 60 { 59 } else { second };
        Time::new(hour, minute, second, nanosecond).ok()
    }

    /// Nanoseconds, from any number of digits. Those past the ninth are dropped.
    fn fraction(&mut self) -> Option<i32> {
        let digits = self.digits(usize::MAX);
        if digits.is_empty() {
            return None;
        }
        format!("{digits:0<9}")[..9].parse().ok()
    }

    fn offset(&mut self) -> Option<SignedDuration> {
        if self.take(&['Z', 'z']).is_some() {
            return Some(SignedDuration::ZERO);
        }
        // A typeset minus sign is as valid as a hyphen.
        let east = self.take(&['+', '-', '\u{2212}'])? == '+';
        let hours: i64 = self.padded(2)?;
        self.take(&[':'])?;
        let minutes: i64 = self.padded(2)?;
        if hours > 23 || minutes > 59 {
            return None;
        }
        let offset = SignedDuration::from_mins(hours * 60 + minutes);
        Some(if east { offset } else { -offset })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One reported test per case, so a failure names the case that broke.
    macro_rules! each {
        (#[doc = $doc:literal] $check:ident { $($name:ident: $case:expr,)+ }) => {
            $(
                #[doc = $doc]
                #[test]
                fn $name() {
                    $check($case);
                }
            )+
        };
    }

    /// Given a single digit day and a short year, when printed in a summary, then both keep their zeros.
    #[test]
    fn english_summary_dates_pad_the_day_and_year() {
        assert_eq!(day("0007-09-01").to_english_padded(), "01 September 0007");
        assert_eq!(day("2024-02-29").to_english_padded(), "29 February 2024");
    }

    /// Given a time just before UTC midnight, when naming a report, then seconds are dropped.
    #[test]
    fn a_report_name_keeps_the_utc_minute() {
        let at = Moment::parse_rfc3339("2024-03-01T00:05:59.999+01:00").unwrap();
        assert_eq!(at.file_stamp_minutes(), "20240229-2305");
    }

    /// Given a time before the epoch, when naming an import, then seconds keep their padding.
    #[test]
    fn an_import_name_keeps_the_utc_second() {
        let at = Moment::parse_rfc3339("1969-01-02T03:04:05.999Z").unwrap();
        assert_eq!(at.file_stamp_seconds(), "19690102_030405");
    }

    /// Given a fraction of a second, when setting aside history, then milliseconds are truncated.
    #[test]
    fn a_history_name_keeps_three_fraction_digits() {
        let at = Moment::parse_rfc3339("2024-02-29T23:59:59.009999999Z").unwrap();
        assert_eq!(at.file_stamp_millis(), "20240229T235959.009Z");
        assert_eq!(
            Day::UNIX_EPOCH.midnight().file_stamp_millis(),
            "19700101T000000.000Z"
        );
    }

    /// Given a fraction of a second, when naming a save snapshot, then milliseconds are truncated.
    #[test]
    fn a_snapshot_name_keeps_three_fraction_digits() {
        let at = Moment::parse_rfc3339("2024-02-29T23:59:59.009999999Z").unwrap();
        assert_eq!(at.file_stamp_snapshot(), "20240229-235959.009");
        assert_eq!(
            Day::UNIX_EPOCH.midnight().file_stamp_snapshot(),
            "19700101-000000.000"
        );
    }

    /// Given a single digit month, day and a short year, when naming an export, then all keep their zeros.
    #[test]
    fn an_export_name_pads_the_whole_day() {
        assert_eq!(day("0007-09-01").file_stamp(), "00070901");
        assert_eq!(day("2024-02-29").file_stamp(), "20240229");
    }

    /// Given noon UTC, when read on the computer's calendar, then the day is the UTC day or the next one
    /// (the places furthest ahead of UTC are 14 hours ahead, the furthest behind 12).
    #[test]
    fn the_local_day_at_noon_utc_is_never_earlier() {
        let noon = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(12 * 3_600);
        let local = Day::in_local_time(noon);
        assert!(
            (0..=1).contains(&local.days_since(Day::UNIX_EPOCH)),
            "{local:?}"
        );
    }

    fn day(text: &str) -> Day {
        Day::parse_strict(text).unwrap()
    }

    /// Given the Unix epoch day, when it starts in UTC, then the timestamp is zero.
    #[test]
    fn the_unix_epoch_day_starts_at_second_zero() {
        assert_eq!(Day::UNIX_EPOCH.to_iso(), "1970-01-01");
        assert_eq!(Day::UNIX_EPOCH.midnight().unix_seconds(), 0);
    }

    /// Given a leap day, when shifting across February in either direction, then the day is counted.
    #[test]
    fn signed_day_shifts_count_leap_day() {
        let leap = day("2024-02-29");
        assert_eq!(leap.add_days(-1), day("2024-02-28"));
        assert_eq!(leap.add_days(1), day("2024-03-01"));
    }

    /// Given a shift beyond the calendar or duration limit, when applied, then it still panics.
    #[test]
    fn shifting_a_day_out_of_range_panics() {
        for (start, days) in [(Day::MAX, 1), (Day::MIN, -1), (Day::MIN, i64::MAX)] {
            assert!(std::panic::catch_unwind(|| start.add_days(days)).is_err());
        }
    }

    /// Given an offset across midnight, when parsed for a draw, then the key keeps the UTC fraction.
    #[test]
    fn a_draw_start_parses_as_a_utc_instant() {
        let start: Moment = "2024-03-01T00:30:00.123+01:00".parse().unwrap();
        assert_eq!(start.to_rfc3339_offset(), "2024-02-29T23:30:00.123+00:00");
    }

    /// Given an impossible date, when parsed for a draw, then no start is returned.
    #[test]
    fn a_draw_start_rejects_an_impossible_day() {
        assert!("2023-02-29T00:00:00Z".parse::<Moment>().is_err());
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
            assert_eq!(value.to_string(), text);
            assert_eq!(day(text), value);
            assert_eq!(
                (value.year(), value.month(), value.day()),
                (year, month, date)
            );
            let json = format!(r#""{text}""#);
            assert_eq!(serde_json::to_string(&value).unwrap(), json);
            assert_eq!(serde_json::from_str::<Day>(&json).unwrap(), value);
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

    /// Given a day before the epoch, when turned into UTC moments, then noon follows midnight on that day.
    #[test]
    fn midnight_and_noon_fall_on_the_requested_utc_day() {
        let date = day("1969-12-31");
        let midnight = date.midnight();
        let noon = date.noon();
        assert!(midnight < noon);
        assert_eq!(midnight.to_rfc3339_z(), "1969-12-31T00:00:00Z");
        assert_eq!(noon.to_rfc3339_z(), "1969-12-31T12:00:00Z");
        assert_eq!(noon.day(), date);
        assert_eq!(noon.unix_seconds(), -43_200);
    }

    /// Given either stored suffix, when a moment is read and written, then each writer keeps its spelling and precision.
    #[test]
    fn both_utc_spellings_round_trip_with_fractional_seconds() {
        for fraction in ["", ".001", ".123400", ".000000001"] {
            let base = format!("2024-02-29T23:59:59{fraction}");
            let offset = format!("{base}+00:00");
            let z = format!("{base}Z");
            for text in [&offset, &z] {
                let value = Moment::parse_rfc3339(text).unwrap();
                assert_eq!(value.to_rfc3339_offset(), offset);
                assert_eq!(value.to_rfc3339_z(), z);
                let json = format!(r#""{text}""#);
                assert_eq!(serde_json::from_str::<Moment>(&json).unwrap(), value);
                assert_eq!(serde_json::to_string(&value).unwrap(), format!(r#""{z}""#));
            }
        }
    }

    /// Given the first or the last second of a day, when put on another day, then it keeps its time.
    #[test]
    fn another_day_keeps_the_time_to_the_millisecond() {
        for time in ["00:00:00", "23:59:59.999"] {
            let at = Moment::parse_rfc3339(&format!("2016-12-31T{time}Z")).unwrap();
            for other in ["2016-12-29", "2017-01-02"] {
                let moved = at.on_day(day(other));
                assert_eq!(moved.day(), day(other));
                assert_eq!(moved.to_rfc3339_z(), format!("{other}T{time}Z"));
            }
        }
    }

    /// Given an offset across midnight, when advancing and rewinding, then the UTC time of day stays fixed.
    #[test]
    fn moving_by_days_preserves_the_utc_time() {
        let start = Moment::parse_rfc3339("1970-01-01T00:30:00.125+01:00").unwrap();
        assert_eq!(start.day(), day("1969-12-31"));
        let end = start.add_days(2);
        assert_eq!(end.to_rfc3339_z(), "1970-01-02T23:30:00.125Z");
        assert_eq!(end.add_days(-2), start);
        let epoch = day("1970-01-01").midnight();
        assert_eq!(end.whole_days_since(epoch), 1);
        assert_eq!(epoch.whole_days_since(end), -1);
    }

    /// Given incomplete or impossible timestamps, when read, then none names a moment.
    #[test]
    fn a_moment_needs_a_real_date_time_and_offset() {
        for text in [
            "bad",
            "2024-01-01",
            "2024-01-01T12:00:00",
            "2025-02-29T12:00:00Z",
        ] {
            assert_eq!(Moment::parse_rfc3339(text), None, "{text}");
        }
    }

    /// Given a time read from the computer, before and after 1970, when it becomes a moment, then the
    /// day and the fraction of the second stay.
    #[test]
    fn a_computer_time_becomes_the_same_moment() {
        let hour_and_a_bit = std::time::Duration::from_millis(3_600_250);
        let epoch = SystemTime::UNIX_EPOCH;
        for (time, text) in [
            (epoch + hour_and_a_bit, "1970-01-01T01:00:00.250Z"),
            (epoch - hour_and_a_bit, "1969-12-31T22:59:59.750Z"),
        ] {
            assert_eq!(Moment::from(time).to_rfc3339_z(), text);
        }
    }

    /// Given a timestamp just after midnight, when read in its own offset, then the day can differ from UTC.
    #[test]
    fn the_written_offset_decides_the_day() {
        assert_eq!(
            Day::parse_in_own_offset("2025-01-01T00:15:00+01:00"),
            Some(day("2025-01-01"))
        );
    }

    /// Given a date without an offset, when read as a timestamp, then no day is returned.
    #[test]
    fn an_incomplete_timestamp_has_no_offset_day() {
        assert_eq!(Day::parse_in_own_offset("2025-01-01T00:15:00"), None);
    }

    /// Given a leap day with a fractional second, when moved to another leap year, then only the year changes.
    #[test]
    fn changing_the_year_keeps_the_utc_time_and_day() {
        let instant = Moment::parse_rfc3339("2024-02-29T23:45:01.125Z").unwrap();
        assert_eq!(
            instant.with_year(2028).unwrap().to_rfc3339_z(),
            "2028-02-29T23:45:01.125Z"
        );
    }

    /// Given a leap day, when the target year has no such day, then the replacement fails.
    #[test]
    fn a_leap_day_moment_has_no_match_in_a_common_year() {
        assert_eq!(day("2024-02-29").noon().with_year(2025), None);
    }

    fn reads_as((text, iso): (&str, &str)) {
        assert_eq!(Day::parse_lenient(text), Some(day(iso)));
    }

    each! {
        /// Given a day written short, signed or with blanks before a number, when read, then it is that day.
        reads_as {
            a_day_with_a_plus_sign_is_read: ("+2026-7-1", "2026-07-01"),
            a_day_with_blanks_before_its_numbers_is_read: ("\t2026- 07-\u{a0}1", "2026-07-01"),
            a_signed_year_with_extra_zeros_is_read: ("+0002026-7-01", "2026-07-01"),
            a_one_digit_year_is_read: ("7-1-2", "0007-01-02"),
            minus_zero_is_the_year_zero: ("-0-1-2", "0000-01-02"),
        }
    }

    fn no_day(text: &str) {
        assert_eq!(Day::parse_lenient(text), None);
    }

    each! {
        /// Given a blank where no number follows, when read, then there is no day.
        no_day {
            a_blank_after_the_year_is_refused: "2026 -07-01",
            a_blank_after_the_month_is_refused: "2026-07 -01",
            a_blank_after_the_day_is_refused: "2026-07-01 ",
        }
    }

    each! {
        /// Given a field with too many digits, a stray sign or none at all, when read, then there is no day.
        no_day {
            a_five_digit_year_without_a_sign_is_refused: "20260-07-01",
            a_three_digit_month_is_refused: "2026-007-01",
            a_three_digit_day_is_refused: "2026-07-011",
            a_signed_month_is_refused: "2026-+7-01",
            a_missing_month_is_refused: "2026--1",
            two_signs_before_the_year_are_refused: "+-2026-07-01",
            a_blank_after_the_sign_is_refused: "+ 2026-07-01",
            a_day_with_slashes_is_refused: "2026/07/01",
            digits_of_another_script_are_refused: "\u{662}026-07-01",
        }
    }

    fn not_in_the_calendar((year, month, day): (i32, u32, u32)) {
        assert_eq!(Day::from_ymd(year, month, day), None);
    }

    each! {
        /// Given a number no date has, when a day is built, then it never wraps into a real one.
        not_in_the_calendar {
            a_year_past_sixteen_bits_does_not_wrap: (65_536 * 8 + 2026, 7, 1),
            the_largest_year_number_has_no_day: (i32::MAX, 7, 1),
            the_smallest_year_number_has_no_day: (i32::MIN, 7, 1),
            a_month_past_eight_bits_does_not_wrap: (2026, 256 + 7, 1),
            a_day_past_eight_bits_does_not_wrap: (2026, 7, 256 + 1),
            the_largest_day_number_has_no_day: (2026, 7, u32::MAX),
            month_zero_has_no_day: (2026, 0, 1),
            day_zero_is_no_day: (2026, 7, 0),
        }
    }

    fn replaces_no_year(year: i32) {
        assert_eq!(day("2026-07-01").with_year(year), None);
        assert_eq!(day("2026-07-01").noon().with_year(year), None);
    }

    each! {
        /// Given a year that no date has, when it replaces a day's year, then there is no such day.
        replaces_no_year {
            the_smallest_year_number_replaces_nothing: i32::MIN,
            the_largest_year_number_replaces_nothing: i32::MAX,
        }
    }

    /// Given a day before year zero, when written, then the sign comes before four digits.
    #[test]
    fn a_year_before_zero_keeps_four_digits_after_its_sign() {
        let date = Day::from_ymd(-1, 7, 2).unwrap();
        assert_eq!(date.to_iso(), "-0001-07-02");
        assert_eq!(date.file_stamp(), "-00010702");
        assert_eq!(date.to_english_padded(), "02 July -0001");
        assert_eq!(date.midnight().to_rfc3339_z(), "-0001-07-02T00:00:00Z");
        assert_eq!(date.noon().file_stamp_minutes(), "-00010702-1200");
    }

    /// Given each month, when printed in a summary, then its English name is written in full.
    #[test]
    fn a_summary_spells_every_month_in_english() {
        let names: Vec<String> = (1..=12)
            .map(|month| Day::from_ymd(2026, month, 1).unwrap().to_english_padded())
            .collect();
        assert_eq!(
            names.join(","),
            "01 January 2026,01 February 2026,01 March 2026,01 April 2026,01 May 2026,\
             01 June 2026,01 July 2026,01 August 2026,01 September 2026,01 October 2026,\
             01 November 2026,01 December 2026"
        );
    }

    /// Given the first and the last day, when shifted by the days between them, then each reaches the other.
    #[test]
    fn a_shift_can_cross_the_whole_calendar() {
        let span = Day::MAX.days_since(Day::MIN);
        assert_eq!(Day::MIN.checked_add_days(span), Some(Day::MAX));
        assert_eq!(Day::MAX.checked_add_days(-span), Some(Day::MIN));
        assert_eq!(Day::MIN.checked_add_days(span + 1), None);
    }

    /// Given a shift of no time at all, when applied, then the day stays.
    #[test]
    fn a_shift_of_zero_keeps_the_day() {
        let leap = day("2024-02-29");
        assert_eq!(leap.add_days(0), leap);
        assert_eq!(leap.checked_add_months(0), Some(leap));
        assert_eq!(leap.noon().add_days(0), leap.noon());
    }

    /// Given the last day of a month, when shifted back over New Year, then a shorter month clips it.
    #[test]
    fn months_count_back_across_new_year() {
        assert_eq!(
            day("2025-03-31").checked_add_months(-13),
            Some(day("2024-02-29"))
        );
        assert_eq!(
            day("2025-01-31").checked_add_months(-2),
            Some(day("2024-11-30"))
        );
    }

    /// Given more days or months than any calendar holds, when shifted, then there is no day.
    #[test]
    fn the_largest_shifts_have_no_day() {
        assert_eq!(Day::UNIX_EPOCH.checked_add_days(i64::MAX), None);
        assert_eq!(Day::UNIX_EPOCH.checked_add_weeks(i64::MIN), None);
        assert_eq!(Day::UNIX_EPOCH.checked_add_months(i32::MAX), None);
    }

    /// Given the last day of the calendar, when its noon is taken, then it is still that day.
    #[test]
    fn the_last_day_has_a_noon() {
        assert_eq!(Day::MAX.noon().day(), Day::MAX);
        assert_eq!(Day::MIN.midnight().day(), Day::MIN);
    }

    fn panics_when_moved((start, days): (Day, i64)) {
        assert!(std::panic::catch_unwind(|| start.noon().add_days(days)).is_err());
    }

    each! {
        /// Given a moment at an end of the calendar, when moved past that end, then it panics.
        panics_when_moved {
            a_moment_cannot_move_past_the_last_day: (Day::MAX, 1),
            a_moment_cannot_move_before_the_first_day: (Day::MIN, -1),
            a_moment_cannot_move_by_an_impossible_span: (Day::UNIX_EPOCH, i64::MIN),
        }
    }

    fn falls_in_second((text, seconds): (&str, i64)) {
        let at = Moment::parse_rfc3339(text).unwrap();
        assert_eq!(at.unix_seconds(), seconds);
    }

    each! {
        /// Given part of a second, when counted from 1970, then it belongs to the second it fell in.
        falls_in_second {
            half_a_second_before_1970_is_second_minus_one: ("1969-12-31T23:59:59.5Z", -1),
            a_nanosecond_before_second_minus_one_is_minus_two: ("1969-12-31T23:59:58.999999999Z", -2),
            a_whole_second_before_1970_is_minus_one: ("1969-12-31T23:59:59Z", -1),
            a_fraction_after_1970_is_dropped: ("1970-01-01T00:00:00.999Z", 0),
        }
    }

    /// Given a nanosecond less than a day, when whole days are counted, then there are none either way.
    #[test]
    fn almost_a_day_is_no_whole_day() {
        let midnight = day("2026-07-01").midnight();
        let almost = Moment::parse_rfc3339("2026-07-01T23:59:59.999999999Z").unwrap();
        assert_eq!(almost.whole_days_since(midnight), 0);
        assert_eq!(midnight.whole_days_since(almost), 0);
        assert_eq!(midnight.add_days(-1).whole_days_since(almost), -1);
    }

    /// Given two places' clocks, when compared, then the earlier instant comes first, whatever its local time.
    #[test]
    fn moments_are_ordered_by_instant() {
        let at = |text| Moment::parse_rfc3339(text).unwrap();
        assert!(at("2026-07-01T09:00:00+09:00") < at("2026-07-01T00:00:00.001Z"));
        assert_eq!(at("2026-07-01T09:00:00+09:00"), at("2026-07-01T00:00:00Z"));
    }

    fn reads_as_noon(text: &str) {
        assert_eq!(Moment::parse_rfc3339(text), Some(day("2026-07-01").noon()));
    }

    each! {
        /// Given a spelling the standard allows, when read, then it names the same moment.
        reads_as_noon {
            a_moment_in_lower_case_is_read: "2026-07-01t12:00:00z",
            a_moment_with_a_space_for_the_t_is_read: "2026-07-01 12:00:00Z",
            a_moment_at_minus_zero_is_read: "2026-07-01T12:00:00-00:00",
            a_moment_with_ten_zeros_of_fraction_is_read: "2026-07-01T12:00:00.0000000000Z",
            a_moment_at_the_largest_offset_is_read: "2026-07-02T11:59:00+23:59",
            a_moment_with_a_typeset_minus_is_read: "2026-07-01T10:30:00\u{2212}01:30",
        }
    }

    /// Given more digits than a nanosecond has, when read, then the rest are dropped, not rounded.
    #[test]
    fn a_fraction_longer_than_a_nanosecond_is_cut() {
        let at = Moment::parse_rfc3339("2026-07-01T12:00:00.1234567899999Z").unwrap();
        assert_eq!(at.to_rfc3339_z(), "2026-07-01T12:00:00.123456789Z");
    }

    /// Given one digit of a second, when written, then the fraction is filled to three digits.
    #[test]
    fn a_tenth_of_a_second_is_written_as_milliseconds() {
        let at = Moment::parse_rfc3339("2026-07-01T12:00:00.1Z").unwrap();
        assert_eq!(at.to_rfc3339_offset(), "2026-07-01T12:00:00.100+00:00");
    }

    fn no_moment(text: &str) {
        assert_eq!(Moment::parse_rfc3339(text), None);
    }

    each! {
        /// Given a timestamp that is nearly in the standard form, when read, then it names no moment.
        no_moment {
            a_moment_without_seconds_is_refused: "2026-07-01T12:00Z",
            an_offset_without_a_colon_is_refused: "2026-07-01T12:00:00+0100",
            an_offset_of_hours_alone_is_refused: "2026-07-01T12:00:00+01",
            an_offset_of_a_whole_day_is_refused: "2026-07-01T12:00:00+24:00",
            an_offset_of_sixty_minutes_is_refused: "2026-07-01T12:00:00+01:60",
            an_offset_with_seconds_is_refused: "2026-07-01T12:00:00+01:00:00",
            a_time_zone_name_after_the_offset_is_refused: "2026-07-01T12:00:00+01:00[Europe/Lisbon]",
            a_time_zone_name_after_the_z_is_refused: "2026-07-01T12:00:00Z[UTC]",
            the_letters_utc_are_refused: "2026-07-01T12:00:00 UTC",
            a_fraction_after_a_comma_is_refused: "2026-07-01T12:00:00,5Z",
            a_point_without_a_fraction_is_refused: "2026-07-01T12:00:00.Z",
            hour_twenty_four_is_refused: "2026-07-01T24:00:00Z",
            minute_sixty_is_refused: "2026-07-01T12:60:00Z",
            second_sixty_one_is_refused: "2026-07-01T12:00:61Z",
            a_moment_with_a_short_month_is_refused: "2026-7-01T12:00:00Z",
            a_moment_with_a_plus_sign_is_refused: "+002026-07-01T12:00:00Z",
            a_moment_with_a_minus_sign_is_refused: "-0001-07-01T12:00:00Z",
            a_blank_before_a_moment_is_refused: " 2026-07-01T12:00:00Z",
            a_blank_after_a_moment_is_refused: "2026-07-01T12:00:00Z ",
            a_moment_without_separators_is_refused: "20260701T120000Z",
        }
    }

    /// Given the first hour of year zero east of UTC, when read, then the moment is in the year before.
    #[test]
    fn an_offset_can_lead_into_the_year_before_zero() {
        let at = Moment::parse_rfc3339("0000-01-01T00:30:00+01:00").unwrap();
        assert_eq!(at.to_rfc3339_offset(), "-0001-12-31T23:30:00+00:00");
    }

    /// Given a number where a date belongs in JSON, when read, then it is refused.
    #[test]
    fn a_number_in_json_is_no_date() {
        assert!(serde_json::from_str::<Day>("20260701").is_err());
        assert!(serde_json::from_str::<Moment>("1782864000").is_err());
    }

    /// Given dates inside a JSON value instead of a text, when read, then both types take them.
    #[test]
    fn dates_are_read_from_a_json_value() {
        let text = |text: &str| serde_json::Value::from(text);
        assert_eq!(
            serde_json::from_value::<Day>(text("2026-7-1")).unwrap(),
            day("2026-07-01")
        );
        assert_eq!(
            serde_json::from_value::<Moment>(text("2026-07-01T12:00:00Z")).unwrap(),
            day("2026-07-01").noon()
        );
    }

    /// Given a day that does not exist, when read from JSON, then it is refused.
    #[test]
    fn an_impossible_day_in_json_is_refused() {
        assert!(serde_json::from_str::<Day>(r#""2026-02-29""#).is_err());
        assert!(serde_json::from_str::<Moment>(r#""2026-02-29T12:00:00Z""#).is_err());
    }

    fn is_written_as((text, written): (&str, &str)) {
        let at = Moment::parse_rfc3339(text).unwrap();
        assert_eq!(at.to_rfc3339_z(), written);
    }

    each! {
        /// Given a leap second, when read, then it is the second before it, with the same fraction.
        is_written_as {
            a_leap_second_reads_as_the_second_before_it: ("2016-12-31T23:59:60Z", "2016-12-31T23:59:59Z"),
            a_leap_second_keeps_its_fraction: ("2016-12-31T23:59:60.25Z", "2016-12-31T23:59:59.250Z"),
        }
    }

    /// Given the two ends of the calendar, when written, then the years are -9999 and 9999.
    #[test]
    fn the_calendar_runs_from_minus_9999_to_9999() {
        assert_eq!(Day::MIN.to_iso(), "-9999-01-01");
        assert_eq!(Day::MAX.to_iso(), "9999-12-31");
    }

    each! {
        /// Given a year just past either end, when a day is built, then there is none.
        not_in_the_calendar {
            the_year_10000_has_no_days: (10_000, 7, 1),
            the_year_minus_10000_has_no_days: (-10_000, 7, 1),
        }
    }

    each! {
        /// Given a text with a year just past either end, when read, then there is no day.
        no_day {
            a_text_with_the_year_10000_is_refused: "+10000-07-01",
            a_text_with_the_year_minus_10000_is_refused: "-10000-07-01",
        }
    }

    /// Given the last hour of the calendar west of UTC, when read, then only the day at that place exists.
    #[test]
    fn a_moment_past_the_calendar_is_refused() {
        let text = "9999-12-31T23:30:00-01:00";
        assert_eq!(Moment::parse_rfc3339(text), None);
        assert_eq!(Day::parse_in_own_offset(text), Some(Day::MAX));
    }

    fn no_clock_in_json(text: &str) {
        assert!(serde_json::from_value::<Moment>(text.into()).is_err());
    }

    each! {
        /// Given a clock in a form the game never wrote, when read from JSON, then it is refused.
        no_clock_in_json {
            a_json_clock_without_padding_is_refused: "2026-7-1T12:00:00Z",
            a_json_clock_ending_in_utc_is_refused: "2026-07-01T12:00:00 UTC",
            a_json_clock_without_a_colon_in_its_offset_is_refused: "2026-07-01T12:00:00+0000",
            a_json_clock_with_a_blank_at_the_end_is_refused: "2026-07-01T12:00:00Z ",
            a_json_clock_before_year_zero_is_refused: "-0001-07-01T12:00:00Z",
        }
    }

    /// Given the last day in range, when a year of eligibility is added, then there is no expiry date.
    #[test]
    fn twelve_months_beyond_the_calendar_have_no_end_date() {
        assert_eq!(Day::MAX.checked_add_months(12), None);
    }
}
