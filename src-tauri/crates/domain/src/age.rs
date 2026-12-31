//! How old someone is on a given day: the one rule every caller shares.

use crate::date::{Day, LegacyDay};

/// The age the game assumes for a birth date it cannot read, so a damaged record reads as an
/// experienced player rather than a youth.
pub const UNKNOWN_BIRTH_AGE: i32 = 30;

/// Whole years between `born` and `on`: the birthday counts from its own day. Compared by
/// month and day, never by day-of-year, which is off by one after 28 February across a leap
/// year.
pub fn age_between(born: impl Into<Day>, on: impl Into<Day>) -> i32 {
    let (born, on) = (born.into(), on.into());
    let had_birthday = (on.month(), on.day()) >= (born.month(), born.day());
    on.year() - born.year() - i32::from(!had_birthday)
}

/// The age on `on` of someone born on `date_of_birth` (`YYYY-MM-DD`), or `None` when the date
/// cannot be read.
pub fn age_on(on: LegacyDay, date_of_birth: &str) -> Option<i32> {
    let born = Day::parse_lenient(date_of_birth)?;
    Some(age_between(born, on))
}

/// The day a year's ages are reckoned on when only the year is known: 1 July, the middle of a
/// season, so a player born in December is not counted a year older for the whole of it.
///
/// Total: a year beyond what a date can hold (no real game has one) reads as the earliest date.
pub fn season_midpoint(year: i32) -> LegacyDay {
    Day::from_ymd(year, 7, 1).unwrap_or(Day::MIN).into()
}

/// Whole years old on `on`, for the ratings and recovery bands that work in unsigned ages. A
/// birth date that cannot be read is `UNKNOWN_BIRTH_AGE`, and a birth after `on` is zero.
pub fn playing_age(on: LegacyDay, date_of_birth: &str) -> u32 {
    u32::try_from(age_on_or_unknown(on, date_of_birth)).unwrap_or(0)
}

/// `age_on`, with a birth date that cannot be read taken as `UNKNOWN_BIRTH_AGE`.
pub fn age_on_or_unknown(on: LegacyDay, date_of_birth: &str) -> i32 {
    age_on(on, date_of_birth).unwrap_or(UNKNOWN_BIRTH_AGE)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(year: i32, month: u32, day: u32) -> LegacyDay {
        Day::from_ymd(year, month, day).unwrap().into()
    }

    /// Given a birth before 1970, when either argument is a Day, then both readings agree on the age.
    #[test]
    fn old_and_new_dates_count_the_same_birthdays() {
        let born = day(1960, 12, 31);
        let on = day(2026, 1, 1);
        assert_eq!(age_between(Day::from(born), on), 65);
        assert_eq!(age_between(born, Day::from(on)), 65);
    }

    /// Given a year outside the calendar, when finding midseason, then the earliest day is used.
    #[test]
    fn an_impossible_season_year_falls_back_to_the_first_day() {
        for year in [i32::MIN, i32::MAX] {
            assert_eq!(Day::from(season_midpoint(year)), Day::MIN);
        }
    }

    /// Given a birthday, when it is the day before, then he is still the younger age.
    #[test]
    fn the_day_before_a_birthday_he_is_still_the_younger_age() {
        assert_eq!(age_between(day(2000, 6, 15), day(2026, 6, 14)), 25);
    }

    /// Given a birthday, when it is the day itself, then he has turned.
    #[test]
    fn on_the_birthday_he_has_turned() {
        assert_eq!(age_between(day(2000, 6, 15), day(2026, 6, 15)), 26);
    }

    /// Given a birthday after 28 February in a leap year, when it is that day in a common year,
    /// then he has turned: day-of-year would say he has not (60 against 61).
    #[test]
    fn a_birthday_after_february_in_a_leap_year_is_counted_on_its_own_day() {
        assert_eq!(age_between(day(2000, 3, 1), day(2026, 3, 1)), 26);
        assert_eq!(age_between(day(2000, 12, 31), day(2026, 12, 31)), 26);
    }

    /// Given the reverse case, when a common-year birthday falls in a leap year, then he has not
    /// turned a day early.
    #[test]
    fn a_common_year_birthday_is_not_early_in_a_leap_year() {
        assert_eq!(age_between(day(1999, 3, 1), day(2024, 2, 29)), 24);
        assert_eq!(age_between(day(1999, 3, 1), day(2024, 3, 1)), 25);
    }

    /// Given someone born on 29 February, when it is 28 February or 1 March of a common year,
    /// then he turns on 1 March.
    #[test]
    fn a_leap_day_birthday_is_reached_on_the_first_of_march() {
        assert_eq!(age_between(day(2000, 2, 29), day(2026, 2, 28)), 25);
        assert_eq!(age_between(day(2000, 2, 29), day(2026, 3, 1)), 26);
    }

    /// Given a birth date nobody can read, when the age is wanted anyway, then it is the assumed age.
    #[test]
    fn an_unreadable_birth_date_is_taken_as_the_assumed_age() {
        assert_eq!(
            age_on_or_unknown(day(2026, 3, 1), "garbage"),
            UNKNOWN_BIRTH_AGE
        );
        assert_eq!(age_on_or_unknown(day(2026, 3, 1), "2000-03-01"), 26);
    }

    /// Given a year and a birth date, when the age is reckoned on the season's midpoint, then a
    /// December birth is a year younger than the year of his birth alone would say.
    #[test]
    fn a_year_alone_is_reckoned_on_the_first_of_july() {
        let midpoint = season_midpoint(2026);
        assert_eq!(midpoint, day(2026, 7, 1));
        assert_eq!(playing_age(midpoint, "2000-12-31"), 25);
        assert_eq!(playing_age(midpoint, "2000-01-01"), 26);
    }

    /// Given a birth after the day asked about or an unreadable one, when the unsigned age is
    /// wanted, then it is zero or the assumed age.
    #[test]
    fn the_unsigned_age_never_goes_negative() {
        assert_eq!(playing_age(day(2026, 7, 1), "2030-01-01"), 0);
        assert_eq!(
            playing_age(day(2026, 7, 1), "garbage"),
            UNKNOWN_BIRTH_AGE as u32
        );
    }

    /// Given a birth date as text, when it is read, then the age follows; unreadable text has none.
    #[test]
    fn a_birth_date_is_read_from_text_and_garbage_has_no_age() {
        assert_eq!(age_on(day(2026, 3, 1), "2000-03-01"), Some(26));
        assert_eq!(age_on(day(2026, 3, 1), "not a date"), None);
        assert_eq!(age_on(day(2026, 3, 1), ""), None);
    }

    /// Given birthdays stored as text, when asked the day before, on and after,
    /// then the age changes exactly once, including a leap birth in either kind of year.
    #[test]
    fn age_on_reads_the_birthday_boundary_from_the_stored_text() {
        for (birth, today, age) in [
            ("2000-02-29", "2024-02-28", 23),
            ("2000-02-29", "2024-02-29", 24),
            ("2000-02-29", "2024-03-01", 24),
            ("2000-02-29", "2025-02-28", 24),
            ("2000-02-29", "2025-03-01", 25),
            ("2000-02-29", "2025-03-02", 25),
            ("2000-7-1", "2026-06-30", 25),
            ("2000-7-1", "2026-07-01", 26),
            ("2000-7-1", "2026-07-02", 26),
        ] {
            assert_eq!(
                age_on(today.parse().unwrap(), birth),
                Some(age),
                "{birth} on {today}"
            );
        }
    }
}
