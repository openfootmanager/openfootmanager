//! The board's ambition: what a club's board asks for beyond what its squad and last season say it
//! should get (#1510).
//!
//! None of these inputs predicts a season's points beyond the Club OVR forecast and the residual
//! carried from last season: they are the board's wishes, not a forecast. So each weighs little,
//! the total is capped, and the player is told they are the board's ambition.

use std::collections::HashMap;

use crate::end_of_season::ladder_tiers;
use crate::game::Game;
use crate::hall_of_fame::is_league_title;
use crate::staff_rating::staff_rating;
use domain::board::{AmbitionFactor, ClubEditionForecast};
use domain::staff::StaffRole;
use domain::team::Team;

/// How many league points a game each factor is worth at the top, or the bottom, of its league:
/// the board's starting wishes, tuned by the final calibration.
const WEIGHTS: [(AmbitionFactor, f64); 5] = [
    (AmbitionFactor::RecentFinishes, 0.04),
    (AmbitionFactor::Honours, 0.02),
    (AmbitionFactor::Resources, 0.03),
    (AmbitionFactor::Staff, 0.01),
    (AmbitionFactor::Reputation, 0.01),
];

/// The most the board's ambition moves a request, either way, in league points a game.
const MOST_PER_GAME: f64 = 0.15;

/// One club's raw ambition inputs. `None` is an input the club has no value for, which asks
/// for nothing either way.
#[derive(Debug, Clone, Default)]
pub(super) struct AmbitionInputs {
    pub(super) recent_finishes: Option<f64>,
    pub(super) honours: Option<f64>,
    pub(super) resources: Option<f64>,
    pub(super) staff: Option<f64>,
    pub(super) reputation: Option<f64>,
}

impl AmbitionInputs {
    fn value(&self, factor: AmbitionFactor) -> Option<f64> {
        match factor {
            AmbitionFactor::RecentFinishes => self.recent_finishes,
            AmbitionFactor::Honours => self.honours,
            AmbitionFactor::Resources => self.resources,
            AmbitionFactor::Staff => self.staff,
            AmbitionFactor::Reputation => self.reputation,
        }
    }
}

/// How much each of the last three league seasons weighs in a club's recent finishes, the latest
/// first. A season with no archived table to measure the finish against is left out.
const RECENT_SEASON_WEIGHTS: [f64; 3] = [0.5, 0.3, 0.2];
/// How many seasons back a league title still counts, and the most titles that count.
const HONOURS_SEASONS: u32 = 5;
const MOST_HONOURS: f64 = 3.0;

/// The ambition inputs of the clubs of one league edition, in the order of `forecasts`.
pub(super) fn ambition_inputs(
    game: &Game,
    forecasts: &[&ClubEditionForecast],
) -> Vec<AmbitionInputs> {
    let tiers = ladder_tiers(game);
    let wage_bills = crate::finances::wage_bills_by_club(game);
    forecasts
        .iter()
        .map(|forecast| {
            let Some(team) = game.teams.iter().find(|team| team.id == forecast.club_id) else {
                return AmbitionInputs::default();
            };
            AmbitionInputs {
                recent_finishes: recent_finishes(game, team, forecast),
                honours: Some(honours(&tiers, team, forecast.season)),
                resources: resources(team, &wage_bills),
                staff: coaching_staff(game, &team.id),
                reputation: Some(f64::from(team.reputation)),
            }
        })
        .collect()
}

/// How far above where its squad ranks the club has finished, over the last three league seasons:
/// the weighted share of each table it finished above, less the share of this edition's clubs its
/// Club OVR ranks above. A season split into two phases counts the mean of the phases it has a
/// table for.
fn recent_finishes(game: &Game, team: &Team, forecast: &ClubEditionForecast) -> Option<f64> {
    let mut weighed = 0.0;
    let mut weights = 0.0;
    for (seasons_ago, weight) in (1..).zip(RECENT_SEASON_WEIGHTS) {
        let Some(season) = forecast.season.checked_sub(seasons_ago) else {
            continue;
        };
        let shares: Vec<f64> = team
            .history
            .iter()
            .filter(|record| record.season == season)
            .filter_map(|record| {
                game.edition_archive
                    .iter()
                    .find(|edition| edition.is_edition_of(&record.competition_id, season))
                    .map(|edition| edition.standings.len())
                    .filter(|size| *size > 1)
                    .map(|size| share_above(record.league_position, size as u32))
            })
            .collect();
        if shares.is_empty() {
            continue;
        }
        weighed += weight * shares.iter().sum::<f64>() / shares.len() as f64;
        weights += weight;
    }
    (weights > 0.0 && forecast.clubs > 1)
        .then(|| weighed / weights - share_above(forecast.ovr_rank, forecast.clubs))
}

/// The share of a table's other places below `place`: 1 at the top, 0 at the bottom.
fn share_above(place: u32, places: u32) -> f64 {
    f64::from(places.saturating_sub(place)) / f64::from(places - 1)
}

/// League titles of the last five seasons before `season`, the latest counting whole and each
/// season further back a fifth less, at most three.
fn honours(tiers: &HashMap<&str, u32>, team: &Team, season: u32) -> f64 {
    team.history
        .iter()
        .filter(|record| record.season < season && season - record.season <= HONOURS_SEASONS)
        .filter(|record| is_league_title(tiers, record))
        .map(|record| {
            f64::from(HONOURS_SEASONS + 1 - (season - record.season)) / f64::from(HONOURS_SEASONS)
        })
        .sum::<f64>()
        .min(MOST_HONOURS)
}

/// The transfer budget against a year of wages, on a log scale, or `None` for a club with no
/// budget or no wage bill.
fn resources(team: &Team, weekly_wage_bills: &HashMap<String, i64>) -> Option<f64> {
    let yearly_wages = weekly_wage_bills.get(&team.id).copied()? * 52;
    (team.transfer_budget > 0 && yearly_wages > 0)
        .then(|| (team.transfer_budget as f64 / yearly_wages as f64).ln())
}

/// The mean rating of the club's assistant managers and coaches, or `None` for a club with none.
fn coaching_staff(game: &Game, club_id: &str) -> Option<f64> {
    let ratings: Vec<f64> = game
        .staff
        .iter()
        .filter(|staff| staff.team_id.as_deref() == Some(club_id))
        .filter(|staff| matches!(staff.role, StaffRole::AssistantManager | StaffRole::Coach))
        .map(|staff| f64::from(staff_rating(staff)))
        .collect();
    (!ratings.is_empty()).then(|| ratings.iter().sum::<f64>() / ratings.len() as f64)
}

/// Where each value stands in its league, from −1 at the bottom to 1 at the top, with level values
/// sharing the middle of the places they span. A club with no value stands at 0, and is not ranked.
fn centred_percentiles(values: &[Option<f64>]) -> Vec<f64> {
    let present: Vec<f64> = values.iter().flatten().copied().collect();
    if present.len() < 2 {
        return vec![0.0; values.len()];
    }
    let span = (present.len() - 1) as f64;
    values
        .iter()
        .map(|value| {
            value.map_or(0.0, |own| {
                let below = present.iter().filter(|other| **other < own).count() as f64;
                let level = present.iter().filter(|other| **other == own).count() as f64;
                let midrank = below + (level - 1.0) / 2.0;
                2.0 * midrank / span - 1.0
            })
        })
        .collect()
}

/// Each club's ambition, in league points a game, factor by factor, in the order of `clubs`. A
/// total beyond the cap is scaled down, every factor alike, so the parts still add up to what the
/// board asks.
pub(super) fn ambition_per_game(clubs: &[AmbitionInputs]) -> Vec<Vec<(AmbitionFactor, f64)>> {
    let percentiles: Vec<(AmbitionFactor, f64, Vec<f64>)> = WEIGHTS
        .iter()
        .map(|(factor, weight)| {
            let values: Vec<Option<f64>> = clubs.iter().map(|club| club.value(*factor)).collect();
            (*factor, *weight, centred_percentiles(&values))
        })
        .collect();
    (0..clubs.len())
        .map(|club| {
            let parts: Vec<(AmbitionFactor, f64)> = percentiles
                .iter()
                .map(|(factor, weight, standing)| {
                    let standing = match factor {
                        AmbitionFactor::Reputation => standing[club].max(0.0),
                        _ => standing[club],
                    };
                    (*factor, weight * standing)
                })
                .collect();
            within_the_cap(parts)
        })
        .collect()
}

/// `parts`, scaled down alike when their total is beyond the cap either way, so they still add up
/// to what the board asks.
fn within_the_cap(parts: Vec<(AmbitionFactor, f64)>) -> Vec<(AmbitionFactor, f64)> {
    let total: f64 = parts.iter().map(|(_, part)| part).sum();
    let scale = if total.abs() > MOST_PER_GAME {
        MOST_PER_GAME / total.abs()
    } else {
        1.0
    };
    parts
        .into_iter()
        .map(|(factor, part)| (factor, part * scale))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{club_in_442, game_with_user_at_user};
    use domain::edition_archive::CompletedEdition;
    use domain::league::StandingEntry;
    use domain::staff::{Staff, StaffAttributes};
    use domain::team::TeamSeasonRecord;

    const EDITION: u32 = 2026;

    fn a_game_with(club_id: &str) -> Game {
        game_with_user_at_user(vec![club_in_442("user"), club_in_442(club_id)], vec![])
    }

    /// `club_id`'s forecast for the edition, its Club OVR ranked `ovr_rank` of `clubs`.
    fn forecast(club_id: &str, ovr_rank: u32, clubs: u32) -> ClubEditionForecast {
        ClubEditionForecast {
            club_id: club_id.into(),
            competition_id: "league".into(),
            season: EDITION,
            ovr_rank,
            clubs,
            ..ClubEditionForecast::default()
        }
    }

    fn record(season: u32, league_position: u32) -> TeamSeasonRecord {
        TeamSeasonRecord {
            season,
            league_position,
            played: 38,
            won: 0,
            drawn: 0,
            lost: 0,
            goals_for: 0,
            goals_against: 0,
            competition_id: "league".into(),
        }
    }

    /// An archived table of `clubs` clubs for `season`.
    fn archived_table(season: u32, clubs: usize) -> CompletedEdition {
        CompletedEdition {
            competition_id: "league".into(),
            season,
            completed_on: String::new(),
            champion_id: String::new(),
            participant_ids: Vec::new(),
            standings: (0..clubs)
                .map(|place| StandingEntry::new(format!("club-{place}")))
                .collect(),
            groups: Vec::new(),
            knockout_rounds: Vec::new(),
            fixtures: Vec::new(),
        }
    }

    fn inputs_of(game: &Game, forecast: &ClubEditionForecast) -> AmbitionInputs {
        ambition_inputs(game, &[forecast]).remove(0)
    }

    /// Given a club that finished 2nd of 20 last season and 11th two seasons ago, with only last
    ///       season's table archived, and whose Club OVR ranks 10th of 20 now
    /// When its recent finishes are read
    /// Then only last season counts, 18 of 19 places above, less the 10 of 19 its squad ranks
    ///      above: 8/19
    #[test]
    fn recent_finishes_are_the_finishes_above_where_the_squad_ranks() {
        let mut game = a_game_with("alpha");
        game.teams[1].history = vec![record(EDITION - 1, 2), record(EDITION - 2, 11)];
        game.edition_archive.push(archived_table(EDITION - 1, 20));

        let inputs = inputs_of(&game, &forecast("alpha", 10, 20));

        let recent = inputs.recent_finishes.unwrap();
        assert!((recent - 8.0 / 19.0).abs() < 1e-12, "{recent}");
    }

    /// Given a club whose last season was split in two phases, the first listed with no archived
    ///       table, the second finished 2nd of 20, and whose Club OVR ranks 10th of 20 now
    /// When its recent finishes are read
    /// Then the phase with a table counts: 8/19, as for a season in one piece
    #[test]
    fn a_split_season_counts_the_phase_with_a_table() {
        let mut game = a_game_with("alpha");
        let untabled_phase = TeamSeasonRecord {
            competition_id: "opening-phase".into(),
            ..record(EDITION - 1, 20)
        };
        game.teams[1].history = vec![untabled_phase, record(EDITION - 1, 2)];
        game.edition_archive.push(archived_table(EDITION - 1, 20));

        let recent = inputs_of(&game, &forecast("alpha", 10, 20))
            .recent_finishes
            .unwrap();

        assert!((recent - 8.0 / 19.0).abs() < 1e-12, "{recent}");
    }

    /// Given a club with no archived table for any of its last three seasons
    /// When its recent finishes are read
    /// Then there are none, and they ask for nothing either way
    #[test]
    fn a_club_with_no_archived_finishes_has_no_recent_finishes() {
        let mut game = a_game_with("alpha");
        game.teams[1].history = vec![record(EDITION - 1, 2)];

        assert_eq!(
            inputs_of(&game, &forecast("alpha", 10, 20)).recent_finishes,
            None
        );
    }

    /// Given a club that won the league last season, three seasons ago and six seasons ago
    /// When its honours are read
    /// Then last season's counts whole, three seasons ago's two fifths less, and six seasons ago's
    ///      not at all: 1.6
    #[test]
    fn honours_count_the_last_five_seasons_titles_the_latest_most() {
        let mut game = a_game_with("alpha");
        game.teams[1].history = vec![
            record(EDITION - 1, 1),
            record(EDITION - 3, 1),
            record(EDITION - 6, 1),
        ];

        let honours = inputs_of(&game, &forecast("alpha", 1, 20)).honours.unwrap();

        assert!((honours - 1.6).abs() < 1e-12, "{honours}");
    }

    /// Given a club whose transfer budget is a year of its wages, and one with no budget
    /// When their resources are read
    /// Then the first is ln 1 = 0, and the second has none
    #[test]
    fn resources_are_the_transfer_budget_against_a_year_of_wages() {
        let mut game = a_game_with("alpha");
        let mut coach = Staff::new(
            "c1".into(),
            "A".into(),
            "Coach".into(),
            "1980-01-01".into(),
            StaffRole::Coach,
            StaffAttributes {
                coaching: 50,
                judging_ability: 50,
                judging_potential: 50,
                physiotherapy: 50,
            },
        );
        coach.team_id = Some("alpha".into());
        coach.wage = 1_000;
        game.staff.push(coach);
        game.teams[1].transfer_budget = 52_000;

        assert_eq!(
            inputs_of(&game, &forecast("alpha", 1, 20)).resources,
            Some(0.0)
        );

        game.teams[1].transfer_budget = 0;
        assert_eq!(inputs_of(&game, &forecast("alpha", 1, 20)).resources, None);
    }

    /// Given a club with an assistant manager rated 70, a coach rated 50 and a scout rated 90
    /// When its coaching staff is read
    /// Then it is the mean of the assistant and the coach, 60: a scout does not coach
    #[test]
    fn the_coaching_staff_is_the_assistants_and_coaches_mean_rating() {
        let mut game = a_game_with("alpha");
        let member = |id: &str, role: StaffRole, value: u8| {
            let mut staff = Staff::new(
                id.into(),
                "A".into(),
                id.into(),
                "1980-01-01".into(),
                role,
                StaffAttributes {
                    coaching: value,
                    judging_ability: value,
                    judging_potential: value,
                    physiotherapy: value,
                },
            );
            staff.team_id = Some("alpha".into());
            staff
        };
        game.staff = vec![
            member("assistant", StaffRole::AssistantManager, 70),
            member("coach", StaffRole::Coach, 50),
            member("scout", StaffRole::Scout, 90),
        ];

        assert_eq!(
            inputs_of(&game, &forecast("alpha", 1, 20)).staff,
            Some(60.0)
        );
    }

    fn part_of(parts: &[(AmbitionFactor, f64)], factor: AmbitionFactor) -> f64 {
        parts
            .iter()
            .find(|(each, _)| *each == factor)
            .map_or(0.0, |(_, part)| *part)
    }

    /// Given five values, two of them level, and a club with none
    /// When their places in the league are worked out
    /// Then the top is 1, the bottom −1, the level pair share the middle of their two places, and
    ///      the club with no value stands at 0
    #[test]
    fn level_values_share_their_places_and_a_missing_value_stands_in_the_middle() {
        let standings = centred_percentiles(&[Some(10.0), Some(5.0), Some(5.0), Some(1.0), None]);

        assert_eq!(standings, vec![1.0, 0.0, 0.0, -1.0, 0.0]);
    }

    /// Given a league where one club has the most of everything and another the least
    /// When the board's ambition is worked out
    /// Then the first is asked for 0.11 points a game more, every weight at the top; the second
    ///      for 0.10 less, since stature never asks for less
    #[test]
    fn the_top_of_every_input_asks_for_each_weight_and_stature_never_asks_for_less() {
        let top = AmbitionInputs {
            recent_finishes: Some(0.5),
            honours: Some(3.0),
            resources: Some(2.0),
            staff: Some(80.0),
            reputation: Some(900.0),
        };
        let bottom = AmbitionInputs {
            recent_finishes: Some(-0.5),
            honours: Some(0.0),
            resources: Some(-2.0),
            staff: Some(40.0),
            reputation: Some(300.0),
        };

        let ambition = ambition_per_game(&[top, bottom]);

        let total = |club: usize| ambition[club].iter().map(|(_, part)| part).sum::<f64>();
        assert!((total(0) - 0.11).abs() < 1e-12, "{}", total(0));
        assert!((total(1) + 0.10).abs() < 1e-12, "{}", total(1));
        assert_eq!(part_of(&ambition[1], AmbitionFactor::Reputation), 0.0);
    }

    /// Given clubs with no inputs at all
    /// When the board's ambition is worked out
    /// Then it asks for nothing either way
    #[test]
    fn a_club_with_no_inputs_has_no_ambition() {
        let ambition = ambition_per_game(&[AmbitionInputs::default(), AmbitionInputs::default()]);

        assert!(ambition.iter().flatten().all(|(_, part)| *part == 0.0));
    }

    /// Given parts that ask for 0.3 points a game in all, two to one, and parts within the cap
    /// When the cap is applied
    /// Then the first are scaled to 0.15 in all, still two to one, and the second are kept
    #[test]
    fn the_cap_holds_the_total_and_keeps_the_parts_in_proportion() {
        let capped = within_the_cap(vec![
            (AmbitionFactor::Resources, -0.2),
            (AmbitionFactor::Honours, -0.1),
        ]);
        let kept = within_the_cap(vec![(AmbitionFactor::Staff, 0.05)]);

        assert!((part_of(&capped, AmbitionFactor::Resources) + 0.1).abs() < 1e-12);
        assert!((part_of(&capped, AmbitionFactor::Honours) + 0.05).abs() < 1e-12);
        assert_eq!(kept, vec![(AmbitionFactor::Staff, 0.05)]);
    }
}
