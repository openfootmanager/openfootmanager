//! What a player did at each club during the season in progress.
//!
//! His season stats are one total for the player. When he changes club mid-season the total
//! carries on, so the rollover would credit all of it to whichever club holds him then. A stint
//! is closed at every move, from what he had done by then, and the rollover credits the club he
//! is with only what he did since he arrived.

use serde::{Deserialize, Serialize};

use crate::date::Day;
use crate::player::{CareerEntry, PlayerSeasonStats};

/// Keep the original ten bytes of a readable movement date, even if a time follows.
fn day_of(date: &str) -> Option<String> {
    let day = date.get(..10)?;
    Day::parse_lenient(day).map(|_| day.to_string())
}

/// What a career row carries of a spell at a club: appearances, goals and assists, and the
/// minutes and ratings its snapshot is made of.
///
/// A tally kept before the minutes were (an older release's save) has none: `minutes` is `None`,
/// which is not `Some(0)`, the spell of a player brought on and taken off in the same minute.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StintTally {
    pub appearances: u32,
    pub goals: u32,
    pub assists: u32,
    /// `None` when the tally did not record them.
    pub minutes: Option<u32>,
    /// The matches that were rated (`PlayerSeasonStats::rated_appearances`).
    pub rated_appearances: u32,
    /// Their ratings added up, in thousandths of a point: a whole number, so a tally stays `Eq`
    /// and what a club's spell added is an exact difference of two totals.
    pub rating_milli: u64,
}

/// One club's share of the season in progress, kept when he left it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClosedStint {
    /// Empty for a spell at no club.
    pub team_id: String,
    /// Empty for a spell at no club: the screens word it in the player's language.
    pub team_name: String,
    pub tally: StintTally,
    /// `YYYY-MM-DD`, the format of a movement's `date`: the day he arrived at the club for this
    /// stint. `None` when he was there as the season began, and for a stint kept before the dates
    /// were (#1402); the career projection then places the row by the order of his visits.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// The day he left the club.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
}

/// The season in progress, split by club. Empty for a save written before the split existed, which
/// credits the whole season to the club that holds him at the rollover, as it always did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SeasonStints {
    /// The previous rollover left this player's retirement review to the next
    /// one because his playing season was unfinished. A move keeps it with him.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub retirement_deferred: bool,
    /// His season totals when he arrived at the club he is with now. Zero at the start of a season.
    pub stats_at_arrival: StintTally,
    /// The clubs he has left since the season began, oldest first.
    pub closed: Vec<ClosedStint>,
    /// `YYYY-MM-DD`: the day he arrived at the club he is with now. `None` when he has been there
    /// since the season began.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
}

impl StintTally {
    fn of(stats: &PlayerSeasonStats) -> Self {
        let rating_total = f64::from(stats.avg_rating) * f64::from(stats.rated_appearances);
        Self {
            appearances: stats.appearances,
            goals: stats.goals,
            assists: stats.assists,
            minutes: Some(stats.minutes_played),
            rated_appearances: stats.rated_appearances,
            // A rating is never negative; the cast cannot truncate a value this size.
            rating_milli: (rating_total.max(0.0) * 1000.0).round() as u64,
        }
    }

    /// What `self` adds to `earlier`; a total that fell below it (the stats were reset some other
    /// way) counts as nothing, never wraps.
    fn since(self, earlier: Self) -> Self {
        Self {
            appearances: self.appearances.saturating_sub(earlier.appearances),
            goals: self.goals.saturating_sub(earlier.goals),
            assists: self.assists.saturating_sub(earlier.assists),
            minutes: self
                .minutes
                .zip(earlier.minutes_at_baseline())
                .map(|(now, then)| now.saturating_sub(then)),
            rated_appearances: self
                .rated_appearances
                .saturating_sub(earlier.rated_appearances),
            rating_milli: self.rating_milli.saturating_sub(earlier.rating_milli),
        }
    }

    /// The minutes a baseline stands for: the ones it kept, or none played when it had no
    /// appearance (the start of a season, whose tally is all zeros). `None` for a baseline with
    /// appearances and no minutes, one an older release kept.
    fn minutes_at_baseline(self) -> Option<u32> {
        self.minutes.or((self.appearances == 0).then_some(0))
    }

    /// The average of the ratings of the matches that were rated; `None` when none was.
    fn average_rating(self) -> Option<f32> {
        (self.rated_appearances > 0).then(|| {
            (self.rating_milli as f64 / (f64::from(self.rated_appearances) * 1000.0)) as f32
        })
    }
}

impl SeasonStints {
    /// He leaves `team_id` on `day`: what he did there since he arrived is kept, and the next
    /// club's stint starts from his totals now. A spell with no appearance is not kept.
    pub(crate) fn close(
        &mut self,
        stats: &PlayerSeasonStats,
        team_id: &str,
        team_name: &str,
        day: &str,
    ) {
        let now = StintTally::of(stats);
        let tally = now.since(self.stats_at_arrival);
        let left_on = day_of(day);
        if tally.appearances > 0 {
            self.closed.push(ClosedStint {
                team_id: team_id.to_string(),
                team_name: team_name.to_string(),
                tally,
                from: self.since.clone(),
                until: left_on.clone(),
            });
        }
        // A spell with no appearance leaves no row, but the day he left it is the day the next
        // club's stint began all the same.
        self.since = left_on;
        self.stats_at_arrival = now;
    }

    /// The appearances of this season he made for the club he is with now.
    pub fn appearances_since_arrival(&self, stats: &PlayerSeasonStats) -> u32 {
        StintTally::of(stats)
            .since(self.stats_at_arrival)
            .appearances
    }

    /// The season's career rows: the clubs he left, then the club he is with now for what he did
    /// since he arrived. A club he never appeared for has no row.
    pub fn career_entries(
        &self,
        season: u32,
        stats: &PlayerSeasonStats,
        current_team_id: &str,
        current_team_name: &str,
    ) -> Vec<CareerEntry> {
        let current = StintTally::of(stats).since(self.stats_at_arrival);
        let current_stint = (current.appearances > 0).then(|| ClosedStint {
            team_id: current_team_id.to_string(),
            team_name: current_team_name.to_string(),
            tally: current,
            from: self.since.clone(),
            until: None,
        });
        let spells: Vec<ClosedStint> = self.closed.iter().cloned().chain(current_stint).collect();
        // Minutes and ratings are kept only when every spell of the season recorded them: a
        // spell an older release closed has none, and the rows of a season that is part
        // known would say less than it was.
        let recorded = spells.iter().all(|spell| spell.tally.minutes.is_some());
        spells
            .into_iter()
            .map(|stint| CareerEntry {
                season,
                team_id: stint.team_id,
                team_name: stint.team_name,
                appearances: stint.tally.appearances,
                goals: stint.tally.goals,
                assists: stint.tally.assists,
                from: stint.from,
                until: stint.until,
                // The season's reset day is the game's to say, not the player's: the rollover
                // stamps it on the rows it writes, with the rating and potential he ends it at.
                season_began_on: None,
                ovr: None,
                potential: None,
                minutes: if recorded { stint.tally.minutes } else { None },
                average_rating: if recorded {
                    stint.tally.average_rating()
                } else {
                    None
                },
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stats(appearances: u32, goals: u32, assists: u32) -> PlayerSeasonStats {
        PlayerSeasonStats {
            appearances,
            goals,
            assists,
            ..PlayerSeasonStats::default()
        }
    }

    /// A season's totals with the minutes played and the `rated` matches whose ratings
    /// average `average`.
    fn played(appearances: u32, minutes: u32, rated: u32, average: f32) -> PlayerSeasonStats {
        PlayerSeasonStats {
            appearances,
            minutes_played: minutes,
            rated_appearances: rated,
            avg_rating: average,
            ..PlayerSeasonStats::default()
        }
    }

    fn row(entry: &CareerEntry) -> (&str, &str, u32, u32, u32) {
        (
            entry.team_id.as_str(),
            entry.team_name.as_str(),
            entry.appearances,
            entry.goals,
            entry.assists,
        )
    }

    /// Given a player with 10 appearances, 4 goals and 2 assists who leaves his club mid-season
    /// When the season's rows are read with 16 appearances, 6 goals and 3 assists by the end
    /// Then the club he left has the first 10, and the club he is with the six since.
    #[test]
    fn a_move_splits_the_season_between_the_two_clubs() {
        let mut stints = SeasonStints::default();
        stints.close(&stats(10, 4, 2), "seller", "Seller FC", "2026-09-01");

        let rows = stints.career_entries(2026, &stats(16, 6, 3), "buyer", "Buyer FC");

        assert_eq!(
            rows.iter().map(row).collect::<Vec<_>>(),
            vec![
                ("seller", "Seller FC", 10, 4, 2),
                ("buyer", "Buyer FC", 6, 2, 1)
            ]
        );
        assert!(rows.iter().all(|entry| entry.season == 2026));
    }

    /// Given a player who left a club after 10 matches (900 minutes, 8 of them rated, averaging
    ///       6.5) and played 6 more at the next (500 minutes, 4 rated more, the season's
    ///       average then 6.9)
    /// When the season's rows are read
    /// Then each row has its own club's minutes and the average of its own rated matches
    #[test]
    fn a_split_season_gives_each_row_its_own_minutes_and_average_rating() {
        let mut stints = SeasonStints::default();
        stints.close(
            &played(10, 900, 8, 6.5),
            "seller",
            "Seller FC",
            "2026-09-01",
        );
        // 8 rated at 6.5 and 4 more at 7.7: twelve in all, averaging 6.9.
        let now = played(16, 1400, 12, 6.9);

        let rows = stints.career_entries(2026, &now, "buyer", "Buyer FC");

        let figures: Vec<_> = rows
            .iter()
            .map(|entry| (entry.minutes, entry.average_rating))
            .collect();
        assert_eq!(figures[0], (Some(900), Some(6.5)));
        assert_eq!(figures[1].0, Some(500));
        let second = figures[1].1.expect("the buyer's matches were rated");
        assert!((second - 7.7).abs() < 0.001, "{second}");
    }

    /// Given a spell at a club in which no match was rated
    /// When the season's row is read
    /// Then it has its minutes and no average (not 0)
    #[test]
    fn a_spell_with_no_rated_match_has_no_average_rating() {
        let stints = SeasonStints::default();

        let rows = stints.career_entries(2026, &played(3, 90, 0, 0.0), "club", "Club FC");

        assert_eq!((rows[0].minutes, rows[0].average_rating), (Some(90), None));
    }

    /// Given a stint an older release closed (it kept no minutes), and a spell at the next
    ///       club that has them
    /// When the season's rows are read
    /// Then no row of that season claims minutes or an average: a season known in part is not
    ///      written as the whole
    #[test]
    fn a_season_with_a_spell_that_kept_no_minutes_records_none() {
        let mut stints = SeasonStints::default();
        stints.closed.push(ClosedStint {
            team_id: "seller".to_string(),
            team_name: "Seller FC".to_string(),
            tally: StintTally {
                appearances: 10,
                ..StintTally::default()
            },
            from: None,
            until: None,
        });
        stints.stats_at_arrival = StintTally {
            appearances: 10,
            ..StintTally::default()
        };

        let rows = stints.career_entries(2026, &played(16, 1400, 12, 6.9), "buyer", "Buyer FC");

        assert_eq!(rows.len(), 2);
        assert!(
            rows.iter()
                .all(|entry| entry.minutes.is_none() && entry.average_rating.is_none())
        );
    }

    /// Given a player who came on and was taken off in the same minute (an appearance, no
    ///       minutes), and one at a club in a season with no baseline from an older release
    /// When the season's row is read
    /// Then the minutes are a recorded 0, not missing: the row has `Some(0)`
    #[test]
    fn an_appearance_of_no_minutes_is_a_recorded_season() {
        let stints = SeasonStints::default();

        let rows = stints.career_entries(2026, &played(1, 0, 0, 0.0), "club", "Club FC");

        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].minutes, Some(0));
    }

    /// Given a player who moved after an appearance of no minutes, then played 90 at the next club
    /// When the season's rows are read
    /// Then the first club's row has `Some(0)` and the second `Some(90)`: neither is missing
    #[test]
    fn a_split_season_with_a_spell_of_no_minutes_keeps_both_rows_recorded() {
        let mut stints = SeasonStints::default();
        stints.close(&played(1, 0, 0, 0.0), "first", "First FC", "2026-09-01");

        let rows = stints.career_entries(2026, &played(3, 90, 0, 0.0), "second", "Second FC");

        assert_eq!(
            rows.iter().map(|entry| entry.minutes).collect::<Vec<_>>(),
            vec![Some(0), Some(90)]
        );
    }

    /// Given a tally written before minutes and ratings were kept
    /// When it is read
    /// Then it loads, with none of them
    #[test]
    fn an_old_tally_loads_without_minutes_or_ratings() {
        let tally: StintTally =
            serde_json::from_str(r#"{"appearances":4,"goals":1,"assists":2}"#).unwrap();

        assert_eq!(
            tally,
            StintTally {
                appearances: 4,
                goals: 1,
                assists: 2,
                ..StintTally::default()
            }
        );
    }

    /// Given a player who has played nothing at a club when he leaves it (or was a free agent)
    /// When the season's rows are read
    /// Then that club has no row, and the club he is with has the whole season.
    #[test]
    fn a_spell_without_an_appearance_has_no_row() {
        let mut stints = SeasonStints::default();
        stints.close(&stats(0, 0, 0), "bench", "Bench FC", "2026-09-01");

        let rows = stints.career_entries(2026, &stats(5, 1, 0), "buyer", "Buyer FC");

        assert_eq!(
            rows.iter().map(row).collect::<Vec<_>>(),
            vec![("buyer", "Buyer FC", 5, 1, 0)]
        );
    }

    /// Given a player who left his club and has not played since
    /// When the season's rows are read
    /// Then only the club he left has a row: nothing is credited to the club that holds him now.
    #[test]
    fn a_player_who_has_not_played_since_arriving_has_no_current_row() {
        let mut stints = SeasonStints::default();
        stints.close(&stats(12, 3, 1), "seller", "Seller FC", "2026-09-01");

        let rows = stints.career_entries(2026, &stats(12, 3, 1), "", "");

        assert_eq!(
            rows.iter().map(row).collect::<Vec<_>>(),
            vec![("seller", "Seller FC", 12, 3, 1)]
        );
    }

    /// Given a save written before stints existed (no baseline, no closed stints)
    /// When the season's rows are read
    /// Then the whole season goes to the club that holds him, as it did.
    #[test]
    fn a_save_with_no_stints_credits_the_whole_season_to_the_current_club() {
        let stints: SeasonStints = serde_json::from_str("{}").unwrap();

        let rows = stints.career_entries(2026, &stats(30, 20, 10), "club", "Club FC");

        assert_eq!(
            rows.iter().map(row).collect::<Vec<_>>(),
            vec![("club", "Club FC", 30, 20, 10)]
        );
    }

    /// Given totals that sit below the baseline (stats were reset some other way)
    /// When the season's rows are read
    /// Then nothing underflows: the current club's tally is zero.
    #[test]
    fn a_total_below_the_baseline_does_not_underflow() {
        let mut stints = SeasonStints::default();
        stints.close(&stats(10, 4, 2), "seller", "Seller FC", "2026-09-01");

        let rows = stints.career_entries(2026, &stats(3, 1, 0), "buyer", "Buyer FC");

        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].team_id, "seller");
    }

    fn days(stint: &ClosedStint) -> (Option<&str>, Option<&str>) {
        (stint.from.as_deref(), stint.until.as_deref())
    }

    /// Given a readable ten-byte date with a space, when a stint closes, then it keeps the original text.
    #[test]
    fn a_move_keeps_the_spelling_of_its_day() {
        let mut stints = SeasonStints::default();
        stints.close(&stats(1, 0, 0), "a", "A", "2026- 7-01T12:00:00Z");
        assert_eq!(stints.since.as_deref(), Some("2026- 7-01"));
    }

    /// Given a player who has been at his club since the season began
    /// When he moves on 1 October and again on 15 January, playing at both
    /// Then the first stint has no start (he was there as the season began) and ends on 1 October,
    ///      the second starts on 1 October and ends on 15 January, and the club he is with now has
    ///      been his since 15 January.
    #[test]
    fn a_move_is_kept_with_the_days_the_stint_began_and_ended() {
        let mut stints = SeasonStints::default();

        stints.close(&stats(10, 4, 2), "first", "First FC", "2026-10-01");
        stints.close(&stats(16, 6, 3), "second", "Second FC", "2027-01-15");

        assert_eq!(
            stints.closed.iter().map(days).collect::<Vec<_>>(),
            vec![
                (None, Some("2026-10-01")),
                (Some("2026-10-01"), Some("2027-01-15"))
            ]
        );
        assert_eq!(stints.since.as_deref(), Some("2027-01-15"));
    }

    /// Given a spell he did not play in (no row of its own)
    /// When it is closed, and the next club's stint after it is closed with appearances
    /// Then the unplayed spell leaves no row, but the day he left it is when the next stint began.
    #[test]
    fn an_unplayed_spell_leaves_no_row_but_still_moves_the_start() {
        let mut stints = SeasonStints::default();

        stints.close(&stats(0, 0, 0), "bench", "Bench FC", "2026-08-20");
        stints.close(&stats(7, 2, 1), "loan", "Loan FC", "2026-12-01");

        assert_eq!(stints.closed.len(), 1);
        assert_eq!(
            days(&stints.closed[0]),
            (Some("2026-08-20"), Some("2026-12-01"))
        );
    }

    /// Given a movement date written with a time, and one that is not a date at all
    /// When the stint is closed
    /// Then the first is kept as its day (one format throughout) and the second as no day.
    #[test]
    fn a_day_is_kept_as_year_month_day_or_not_at_all() {
        let mut stints = SeasonStints::default();

        stints.close(&stats(4, 0, 0), "a", "A", "2026-10-01T00:00:00Z");
        stints.close(&stats(8, 0, 0), "b", "B", "sometime");

        assert_eq!(days(&stints.closed[0]), (None, Some("2026-10-01")));
        assert_eq!(days(&stints.closed[1]), (Some("2026-10-01"), None));
        assert_eq!(stints.since, None);
    }

    /// Given stints that carry days, and the club he is with now since 15 January
    /// When the season's rows are read
    /// Then each row carries its stint's days, and the row for the club he is with has no end.
    #[test]
    fn the_rows_carry_the_days_of_their_stints() {
        let mut stints = SeasonStints::default();
        stints.close(&stats(10, 4, 2), "seller", "Seller FC", "2027-01-15");

        let rows = stints.career_entries(2026, &stats(16, 6, 3), "buyer", "Buyer FC");

        assert_eq!(
            rows.iter()
                .map(|entry| (entry.from.as_deref(), entry.until.as_deref()))
                .collect::<Vec<_>>(),
            vec![(None, Some("2027-01-15")), (Some("2027-01-15"), None)]
        );
    }

    /// Given stints with no days (a save from before they were kept) and stints with days
    /// When each is written out
    /// Then the old shape reads back with no days, and a day that is not there is not written, so
    ///      no file fills with nulls.
    #[test]
    fn days_that_are_not_there_are_neither_written_nor_required() {
        let old: SeasonStints = serde_json::from_str(
            r#"{"closed":[{"team_id":"a","team_name":"A","tally":{"appearances":3}}]}"#,
        )
        .unwrap();
        assert_eq!(days(&old.closed[0]), (None, None));
        assert_eq!(old.since, None);

        let written = serde_json::to_value(&old).unwrap();
        assert!(written.get("since").is_none());
        assert!(written["closed"][0].get("from").is_none());
        assert!(written["closed"][0].get("until").is_none());

        let mut dated = SeasonStints::default();
        dated.close(&stats(5, 0, 0), "a", "A", "2026-10-01");
        let back: SeasonStints =
            serde_json::from_value(serde_json::to_value(&dated).unwrap()).unwrap();
        assert_eq!(back, dated);
        assert_eq!(back.since.as_deref(), Some("2026-10-01"));
    }
}
