use domain::date::{Day, LegacyMoment, Moment};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct GameClock {
    pub current_date: LegacyMoment,
    pub start_date: LegacyMoment,
}

impl GameClock {
    pub fn new(start_date: LegacyMoment) -> Self {
        Self::at(start_date.into())
    }

    pub fn at(start: Moment) -> Self {
        let start_date = start.into();
        Self {
            current_date: start_date,
            start_date,
        }
    }

    pub fn today(&self) -> Day {
        self.now().day()
    }

    pub fn now(&self) -> Moment {
        self.current_date.into()
    }

    pub fn advance_days(&mut self, days: i64) {
        self.current_date = self.now().add_days(days).into();
    }

    pub fn get_date(&self) -> Moment {
        self.now()
    }
}

#[cfg(test)]
mod tests {
    use super::GameClock;
    use domain::date::{Day, Moment};

    /// Given a fractional opening time, when the clock starts, then both saved fields keep the instant.
    #[test]
    fn both_clock_fields_start_at_the_same_moment() {
        let opening = "2026-12-31T23:59:59.125Z";
        let clock = GameClock::at(opening.parse().unwrap());
        let saved = serde_json::to_value(clock).unwrap();
        assert_eq!(saved["current_date"], opening);
        assert_eq!(saved["start_date"], opening);
    }

    /// Given a clock moved back a day, when both accessors are read, then they agree on the current UTC day.
    #[test]
    fn the_clock_reads_the_current_day_and_instant_after_rewinding() {
        let mut clock = GameClock::new("1970-01-01T00:15:00.123Z".parse().unwrap());
        clock.advance_days(-1);
        assert_eq!(clock.today(), Day::from_ymd(1969, 12, 31).unwrap());
        assert_eq!(clock.now().to_rfc3339_z(), "1969-12-31T00:15:00.123Z");
        assert_eq!(clock.now(), Moment::from(clock.current_date));
        assert_eq!(clock.get_date(), clock.now());
    }

    /// Given a shift beyond the calendar or duration range, when applied, then the clock still panics.
    #[test]
    fn advancing_out_of_range_panics() {
        for (start, days) in [(Day::MAX, 1), (Day::MIN, -1), (Day::MIN, i64::MAX)] {
            let mut clock = GameClock::at(start.midnight());
            assert!(std::panic::catch_unwind(move || clock.advance_days(days)).is_err());
        }
    }

    /// Given the last day of a year or a February boundary, when time advances,
    /// then the clock preserves the opening instant and time of day.
    #[test]
    fn advancing_the_clock_keeps_leap_day_only_in_leap_years() {
        for (start, days, end) in [
            ("2023-12-31", 1, "2024-01-01"),
            ("2024-02-28", 1, "2024-02-29"),
            ("2024-02-29", 1, "2024-03-01"),
            ("2025-02-28", 1, "2025-03-01"),
            ("2000-02-28", 2, "2000-03-01"),
            ("2100-02-28", 2, "2100-03-02"),
        ] {
            let opening = format!("{start}T23:45:12Z");
            let mut clock = GameClock::new(opening.parse().unwrap());
            clock.advance_days(days);
            let saved = serde_json::to_value(clock).unwrap();
            assert_eq!(saved["start_date"], opening);
            assert_eq!(saved["current_date"], format!("{end}T23:45:12Z"), "{start}");
        }
    }
}
