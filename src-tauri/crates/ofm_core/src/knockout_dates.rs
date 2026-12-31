//! The one rule for when a knockout round is played.

use crate::calendar_booking::too_close;
use domain::date::Day;
use std::collections::BTreeSet;

/// How far past its earliest date a round is searched for: bounded only so that a defect
/// cannot hang a load; by the rulings it must never be reached.
pub const SEARCH_CAP_DAYS: i64 = 730;

pub(crate) fn candidate_days(first: Day) -> impl Iterator<Item = Day> {
    (0..=SEARCH_CAP_DAYS).map_while(move |offset| first.checked_add_days(offset))
}

/// The first date a knockout round may be played: no earlier than the cup's own grid date and
/// the previous round's actual last match plus the round gap, not on a blackout date and not
/// within the rest window of `other_cup_dates`: the dates other cups play the clubs of this
/// round, which is for the caller to choose — unrelated cups must not be in it.
pub fn knockout_round_date(
    grid_date: Day,
    previous_round_last: Option<Day>,
    round_gap_days: u32,
    blackout: &BTreeSet<Day>,
    other_cup_dates: &BTreeSet<Day>,
) -> Option<Day> {
    let after_previous =
        previous_round_last.and_then(|last| last.checked_add_days(i64::from(round_gap_days)));
    let earliest = after_previous.map_or(grid_date, |date| date.max(grid_date));
    candidate_days(earliest).find(|date| {
        !blackout.contains(date) && !other_cup_dates.iter().any(|other| too_close(*date, *other))
    })
}

/// A published tie waits for its actual feeders, including feeders moved after it was drawn.
/// The caller supplies settled dates so club and national calendars use the same dependency rule.
pub(crate) fn fixture_not_before(
    competition: &domain::league::League,
    fixture_id: &str,
    authored: Day,
    first_day: Day,
    mut settled_date: impl FnMut(&str) -> Option<Day>,
) -> Day {
    let first = authored.max(first_day);
    let Some(round) = competition
        .knockout_rounds
        .iter()
        .position(|round| round.fixture_ids.iter().any(|id| id == fixture_id))
    else {
        return first;
    };
    let last_feeder = competition
        .knockout_rounds
        .get(round.wrapping_sub(1))
        .into_iter()
        .flat_map(|previous| &previous.fixture_ids)
        .filter_map(|id| settled_date(id))
        .max();
    let wait = i64::from(competition.rules.knockout_round_gap_days.max(1));
    last_feeder
        .and_then(|last| last.checked_add_days(wait))
        .map_or(first, |date| date.max(first))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Given the last day, when searching for a fixture slot, then the search stops without wrapping.
    #[test]
    fn a_search_includes_the_last_representable_day() {
        assert_eq!(candidate_days(Day::MAX).collect::<Vec<_>>(), vec![Day::MAX]);
    }

    /// Given the normal search range, when no date overflows, then both ends are candidates.
    #[test]
    fn a_search_includes_the_day_at_the_cap() {
        let start = day(2033, 1, 1);
        assert_eq!(candidate_days(start).last(), Some(day(2035, 1, 1)));
    }

    fn day(y: i32, m: u32, d: u32) -> Day {
        Day::from_ymd(y, m, d).unwrap()
    }

    fn none() -> BTreeSet<Day> {
        BTreeSet::new()
    }

    /// Given a previous round that finished late, when the next round is dated, then it follows the
    /// actual last match by the gap, not the grid date.
    #[test]
    fn a_round_follows_the_actual_end_of_the_previous_one() {
        let date = knockout_round_date(
            day(2033, 10, 1),
            Some(day(2033, 10, 20)),
            14,
            &none(),
            &none(),
        );
        assert_eq!(date, Some(day(2033, 11, 3)));
    }

    /// Given a previous round that finished early, when the next round is dated, then the grid date holds.
    #[test]
    fn the_grid_date_holds_when_the_previous_round_was_early() {
        let date = knockout_round_date(
            day(2033, 12, 1),
            Some(day(2033, 10, 20)),
            14,
            &none(),
            &none(),
        );
        assert_eq!(date, Some(day(2033, 12, 1)));
    }

    /// Given a blackout over the first days, when a round is dated, then it lands on the first day after.
    #[test]
    fn a_round_moves_off_a_blackout() {
        let blackout: BTreeSet<_> = (1..=4).map(|d| day(2033, 11, d)).collect();
        let date = knockout_round_date(day(2033, 11, 1), None, 14, &blackout, &none());
        assert_eq!(date, Some(day(2033, 11, 5)));
    }

    /// Given another cup's round nearby, when a round is dated, then it keeps the rest window from it.
    #[test]
    fn a_round_keeps_the_rest_window_from_another_cups_round() {
        let others = BTreeSet::from([day(2033, 11, 1)]);
        let date = knockout_round_date(day(2033, 11, 1), None, 14, &none(), &others);
        assert_eq!(date, Some(day(2033, 11, 4)));
    }

    /// Given a calendar blocked past the search cap, when a round is dated, then there is no date: a bug, never a spill.
    #[test]
    fn a_blocked_calendar_returns_none_instead_of_hanging() {
        let blackout: BTreeSet<_> = (0..=SEARCH_CAP_DAYS)
            .map(|d| day(2033, 1, 1).add_days(d))
            .collect();
        assert_eq!(
            knockout_round_date(day(2033, 1, 1), None, 0, &blackout, &none()),
            None
        );
    }
}
