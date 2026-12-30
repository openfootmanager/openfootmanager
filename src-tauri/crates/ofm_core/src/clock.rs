use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct GameClock {
    pub current_date: DateTime<Utc>,
    pub start_date: DateTime<Utc>,
}

impl GameClock {
    pub fn new(start_date: DateTime<Utc>) -> Self {
        Self {
            current_date: start_date,
            start_date,
        }
    }

    pub fn advance_days(&mut self, days: i64) {
        self.current_date += Duration::days(days);
    }

    pub fn get_date(&self) -> DateTime<Utc> {
        self.current_date
    }
}

#[cfg(test)]
mod tests {
    use super::GameClock;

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
