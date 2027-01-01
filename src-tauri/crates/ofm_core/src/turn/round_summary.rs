use crate::game::Game;
use crate::matchday::LeagueRoundContext;
use crate::scoring_order::{ScoringRecord, by_goals};
use domain::league::{Fixture, FixtureStatus, StandingEntry, sort_standings};
use domain::player::Player;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::HashMap;
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RoundSummary {
    pub matchday: u32,
    pub is_complete: bool,
    pub pending_fixture_count: u32,
    pub completed_results: Vec<RoundResultSummary>,
    pub standings_delta: Vec<StandingDelta>,
    pub notable_upset: Option<NotableUpset>,
    pub top_scorer_delta: Vec<TopScorerDelta>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub struct RoundResultSummary {
    pub fixture_id: String,
    pub home_team_id: String,
    pub home_team_name: String,
    pub away_team_id: String,
    pub away_team_name: String,
    pub home_goals: u8,
    pub away_goals: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub struct StandingDelta {
    pub team_id: String,
    pub team_name: String,
    pub previous_position: u32,
    pub current_position: u32,
    pub points: u32,
    pub points_delta: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub struct NotableUpset {
    pub fixture_id: String,
    pub favorite_team_id: String,
    pub favorite_team_name: String,
    pub favorite_strength: f64,
    pub underdog_team_id: String,
    pub underdog_team_name: String,
    pub underdog_strength: f64,
    pub strength_gap: f64,
    pub home_goals: u8,
    pub away_goals: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub struct TopScorerDelta {
    pub player_id: String,
    pub player_name: String,
    pub team_id: String,
    pub previous_rank: u32,
    pub current_rank: u32,
    pub previous_goals: u32,
    pub current_goals: u32,
}

/// A scorer before the round and after it.
struct ScorerSnapshot<'a> {
    player: &'a Player,
    before: ScoringRecord<'a>,
    now: ScoringRecord<'a>,
}

/// The league matches played on one date. A round postponed in part is summarised once per date, and
/// a match moved to another day appears under the day it is played, not the day it was first set.
pub fn build_round_summary(game: &Game, round: &LeagueRoundContext) -> Option<RoundSummary> {
    let league = game.league.as_ref()?;
    let matchday = round.matchday;
    let previous_standings = round.previous_standings.as_slice();
    let round_fixtures: Vec<&Fixture> = league
        .fixtures
        .iter()
        .filter(|fixture| fixture.date == round.date && fixture.counts_for_league_standings())
        .collect();

    if round_fixtures.is_empty() {
        return None;
    }

    let completed_fixtures: Vec<&Fixture> = round_fixtures
        .iter()
        .copied()
        .filter(|fixture| fixture.status == FixtureStatus::Completed && fixture.result.is_some())
        .collect();

    if completed_fixtures.is_empty() {
        return None;
    }

    let completed_results = completed_fixtures
        .iter()
        .filter_map(|fixture| {
            let result = fixture.result.as_ref()?;
            Some(RoundResultSummary {
                fixture_id: fixture.id.clone(),
                home_team_id: fixture.home_team_id.clone(),
                home_team_name: game.team_name_or_id(&fixture.home_team_id),
                away_team_id: fixture.away_team_id.clone(),
                away_team_name: game.team_name_or_id(&fixture.away_team_id),
                home_goals: result.home_goals,
                away_goals: result.away_goals,
            })
        })
        .collect();

    let pending_fixture_count = (round_fixtures.len() - completed_fixtures.len()) as u32;

    Some(RoundSummary {
        matchday,
        is_complete: pending_fixture_count == 0,
        pending_fixture_count,
        completed_results,
        standings_delta: build_standings_delta(
            game,
            previous_standings,
            &league.sorted_standings(),
        ),
        notable_upset: build_notable_upset(game, &completed_fixtures),
        top_scorer_delta: build_top_scorer_delta(game, &league.id, &completed_fixtures),
    })
}

fn build_standings_delta(
    game: &Game,
    previous_standings: &[StandingEntry],
    current_standings: &[StandingEntry],
) -> Vec<StandingDelta> {
    let previous_sorted = sort_standings(previous_standings.to_vec());
    let current_sorted = sort_standings(current_standings.to_vec());

    let previous_positions: HashMap<&str, u32> = previous_sorted
        .iter()
        .enumerate()
        .map(|(index, entry)| (entry.team_id.as_str(), index as u32 + 1))
        .collect();
    let previous_points: HashMap<&str, u32> = previous_sorted
        .iter()
        .map(|entry| (entry.team_id.as_str(), entry.points))
        .collect();

    current_sorted
        .iter()
        .enumerate()
        .map(|(index, entry)| StandingDelta {
            team_id: entry.team_id.clone(),
            team_name: game.team_name_or_id(&entry.team_id),
            previous_position: previous_positions
                .get(entry.team_id.as_str())
                .copied()
                .unwrap_or(index as u32 + 1),
            current_position: index as u32 + 1,
            points: entry.points,
            points_delta: entry.points as i32
                - previous_points
                    .get(entry.team_id.as_str())
                    .copied()
                    .unwrap_or(entry.points) as i32,
        })
        .collect()
}

fn build_notable_upset(game: &Game, fixtures: &[&Fixture]) -> Option<NotableUpset> {
    fixtures
        .iter()
        .filter_map(|fixture| {
            let result = fixture.result.as_ref()?;
            // A level scoreline is only a non-result when nothing breaks the
            // tie. A knockout decided on penalties is level on goals but still
            // has a winner, so it can be a giant-killing upset.
            let decided_by_penalties =
                result.home_penalties.is_some() && result.away_penalties.is_some();
            if result.home_goals == result.away_goals && !decided_by_penalties {
                return None;
            }

            // Who was the favourite is a judgement of the clubs, so it reads Club OVR with the
            // players available today. An unrated club makes no headline.
            let today = crate::club_rating::Availability::Today;
            let home_strength = crate::club_rating::club_ovr(game, &fixture.home_team_id, today)?;
            let away_strength = crate::club_rating::club_ovr(game, &fixture.away_team_id, today)?;

            let (
                favorite_team_id,
                favorite_team_name,
                favorite_strength,
                underdog_team_id,
                underdog_team_name,
                underdog_strength,
            ) = if home_strength > away_strength {
                (
                    fixture.home_team_id.clone(),
                    game.team_name_or_id(&fixture.home_team_id),
                    home_strength,
                    fixture.away_team_id.clone(),
                    game.team_name_or_id(&fixture.away_team_id),
                    away_strength,
                )
            } else if away_strength > home_strength {
                (
                    fixture.away_team_id.clone(),
                    game.team_name_or_id(&fixture.away_team_id),
                    away_strength,
                    fixture.home_team_id.clone(),
                    game.team_name_or_id(&fixture.home_team_id),
                    home_strength,
                )
            } else {
                return None;
            };

            let winner_id = if result.advancing_is_home() {
                fixture.home_team_id.as_str()
            } else {
                fixture.away_team_id.as_str()
            };

            if winner_id != underdog_team_id {
                return None;
            }

            Some(NotableUpset {
                fixture_id: fixture.id.clone(),
                favorite_team_id,
                favorite_team_name,
                favorite_strength,
                underdog_team_id,
                underdog_team_name,
                underdog_strength,
                strength_gap: (favorite_strength - underdog_strength).abs(),
                home_goals: result.home_goals,
                away_goals: result.away_goals,
            })
        })
        .max_by(|left, right| {
            left.strength_gap
                .partial_cmp(&right.strength_gap)
                .unwrap_or(Ordering::Equal)
        })
}

/// The division's own top scorers, as its awards count them: each player's goals in this division's
/// matches (`Player::division_stats`), not his season total across every competition. A player of
/// another competition, whose season may be well under way, is not among them.
///
/// Two level on goals are ranked as everywhere else (`scoring_order::by_goals`). A match's report does
/// not say how long anybody played, so the ranks before the round go by the minutes after it.
fn build_top_scorer_delta(
    game: &Game,
    division_id: &str,
    fixtures: &[&Fixture],
) -> Vec<TopScorerDelta> {
    let round_goals = round_goal_counts(fixtures);
    let round_assists = round_assist_counts(fixtures);
    let in_round = |counts: &HashMap<&str, u32>, player: &Player| {
        counts.get(player.id.as_str()).copied().unwrap_or(0)
    };
    let mut scorers: Vec<ScorerSnapshot> = game
        .players
        .iter()
        .filter_map(|player| {
            let now = ScoringRecord::of(player, player.division_stats(division_id)?);
            let before = ScoringRecord {
                goals: now.goals.saturating_sub(in_round(&round_goals, player)),
                assists: now.assists.saturating_sub(in_round(&round_assists, player)),
                ..now
            };
            (now.goals > 0).then_some(ScorerSnapshot {
                player,
                before,
                now,
            })
        })
        .collect();

    scorers.sort_by(|left, right| by_goals(&left.before, &right.before));
    let previous_ranks: HashMap<&str, u32> = (1..)
        .zip(&scorers)
        .map(|(rank, scorer)| (scorer.player.id.as_str(), rank))
        .collect();
    scorers.sort_by(|left, right| by_goals(&left.now, &right.now));

    (1..)
        .zip(&scorers)
        .map(|(current_rank, scorer)| {
            let player = scorer.player;
            TopScorerDelta {
                player_id: player.id.clone(),
                player_name: scorer_display_name(&player.full_name, &player.match_name),
                team_id: player.team_id.clone().unwrap_or_default(),
                previous_rank: previous_ranks[player.id.as_str()],
                current_rank,
                previous_goals: scorer.before.goals,
                current_goals: scorer.now.goals,
            }
        })
        .collect()
}

fn scorer_display_name(full_name: &str, match_name: &str) -> String {
    let mut characters = match_name.chars();
    let starts_with_initial =
        characters.next().is_some_and(char::is_alphabetic) && characters.next() == Some('.');
    let first_name = full_name.split_whitespace().next();
    if starts_with_initial || first_name == match_name.split_whitespace().next() {
        return match_name.to_string();
    }

    let initial = first_name.and_then(|first_name| first_name.chars().next());
    match initial {
        Some(initial) => format!("{initial}. {match_name}"),
        None => match_name.to_string(),
    }
}

fn round_goal_counts<'a>(fixtures: &[&'a Fixture]) -> HashMap<&'a str, u32> {
    count_each(
        fixtures
            .iter()
            .filter_map(|fixture| fixture.result.as_ref())
            .flat_map(|result| result.home_scorers.iter().chain(&result.away_scorers))
            .map(|goal| goal.player_id.as_str()),
    )
}

/// Counted as the match counted them for the players' stats: a penalty has no assist.
fn round_assist_counts<'a>(fixtures: &[&'a Fixture]) -> HashMap<&'a str, u32> {
    count_each(
        fixtures
            .iter()
            .filter_map(|fixture| fixture.result.as_ref()?.report.as_ref())
            .flat_map(|report| &report.events)
            .filter(|event| event.event_type == "Goal")
            .filter_map(|event| event.secondary_player_id.as_deref()),
    )
}

fn count_each<'a>(player_ids: impl Iterator<Item = &'a str>) -> HashMap<&'a str, u32> {
    let mut counts = HashMap::new();
    for player_id in player_ids {
        *counts.entry(player_id).or_insert(0) += 1;
    }
    counts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::GameClock;
    use domain::date::Day;
    use domain::league::{
        CompactMatchEvent, CompactMatchReport, FixtureCompetition, GoalEvent, League, MatchResult,
    };
    use domain::manager::Manager;
    use domain::player::{PlayerSeasonStats, Position};

    use crate::test_support::rated_player;

    fn game_with(fixtures: Vec<Fixture>) -> Game {
        let manager = Manager::new(
            "mgr".into(),
            "A".into(),
            "B".into(),
            "1980-01-01".into(),
            "England".into(),
        );
        let clock = GameClock::new(Day::from_ymd(2033, 3, 1).unwrap().noon());
        let mut game = Game::new(clock, manager, vec![], vec![], vec![], vec![]);
        let teams: Vec<String> = ["a", "b", "c", "d", "e", "f"].map(String::from).to_vec();
        let mut league = League::new("league".into(), "League".into(), 2033, &teams);
        league.standings = teams
            .iter()
            .map(|t| StandingEntry::new(t.clone()))
            .collect();
        league.fixtures = fixtures;
        game.league = Some(league);
        game
    }

    fn fixture(id: &str, matchday: u32, date: &str, home: &str, away: &str, done: bool) -> Fixture {
        Fixture {
            id: id.into(),
            competition_id: "league".into(),
            matchday,
            date: date.into(),
            home_team_id: home.into(),
            away_team_id: away.into(),
            status: if done {
                FixtureStatus::Completed
            } else {
                FixtureStatus::Scheduled
            },
            result: done.then(|| MatchResult {
                home_goals: 2,
                away_goals: 1,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn round(game: &Game, date: &str, matchday: u32) -> LeagueRoundContext {
        LeagueRoundContext {
            date: date.into(),
            matchday,
            previous_standings: game.league.as_ref().unwrap().standings.clone(),
        }
    }

    fn ids(summary: &RoundSummary) -> Vec<&str> {
        summary
            .completed_results
            .iter()
            .map(|r| r.fixture_id.as_str())
            .collect()
    }

    /// Given a round whose second match was postponed and played three days later, when the summary of
    /// the round's date is built, then only the match played that day is in it.
    #[test]
    fn a_match_not_played_on_the_round_date_is_not_in_that_summary() {
        let game = game_with(vec![
            fixture("f1", 5, "2033-03-08", "a", "b", true),
            fixture("f2", 5, "2033-03-11", "c", "d", true),
        ]);
        let summary = build_round_summary(&game, &round(&game, "2033-03-08", 5)).unwrap();
        assert_eq!(ids(&summary), vec!["f1"]);
        assert!(summary.is_complete);
        assert_eq!(summary.pending_fixture_count, 0);
    }

    /// Given the same round, when the summary of the later date is built, then the moved match appears
    /// there, under the day it is played.
    #[test]
    fn the_moved_match_appears_in_the_summary_of_the_day_it_is_played() {
        let game = game_with(vec![
            fixture("f1", 5, "2033-03-08", "a", "b", true),
            fixture("f2", 5, "2033-03-11", "c", "d", true),
        ]);
        let summary = build_round_summary(&game, &round(&game, "2033-03-11", 5)).unwrap();
        assert_eq!(ids(&summary), vec!["f2"]);
    }

    /// Given a match of the date that has not been played, when the summary is built, then it counts as pending.
    #[test]
    fn a_scheduled_match_on_the_date_counts_as_pending() {
        let game = game_with(vec![
            fixture("f1", 5, "2033-03-08", "a", "b", true),
            fixture("f3", 5, "2033-03-08", "e", "f", false),
        ]);
        let summary = build_round_summary(&game, &round(&game, "2033-03-08", 5)).unwrap();
        assert_eq!(
            (summary.is_complete, summary.pending_fixture_count),
            (false, 1)
        );
    }

    /// Given a late match of one round and an on-time match of the next on one date, when the summary
    /// is built, then both are listed.
    #[test]
    fn two_matchdays_played_on_one_date_are_both_listed() {
        let game = game_with(vec![
            fixture("late", 20, "2033-03-08", "a", "b", true),
            fixture("ontime", 21, "2033-03-08", "c", "d", true),
        ]);
        let summary = build_round_summary(&game, &round(&game, "2033-03-08", 20)).unwrap();
        assert_eq!(ids(&summary), vec!["late", "ontime"]);
    }

    /// Given a friendly on the same date, when the summary is built, then it is not part of the round.
    #[test]
    fn friendlies_are_not_part_of_the_round() {
        let mut friendly = fixture("fr", 0, "2033-03-08", "e", "f", true);
        friendly.competition = FixtureCompetition::Friendly;
        let game = game_with(vec![
            fixture("f1", 5, "2033-03-08", "a", "b", true),
            friendly,
        ]);
        let summary = build_round_summary(&game, &round(&game, "2033-03-08", 5)).unwrap();
        assert_eq!(ids(&summary), vec!["f1"]);
    }

    fn scorer(id: &str, [goals, assists, minutes_played]: [u32; 3]) -> Player {
        let mut player = rated_player(id, "a", Position::Forward, 60);
        player.league_stats_by_competition.insert(
            "league".into(),
            PlayerSeasonStats {
                goals,
                assists,
                minutes_played,
                ..Default::default()
            },
        );
        player
    }

    /// Given three players on five goals, after a round in which Zico scored his fifth from Moran's
    ///       first assist, and Abel has played more than Zico and less than Moran
    /// When the summary is built
    /// Then Moran leads by his assist and Zico is ahead of Abel by his minutes. Before the round Abel
    ///      led Moran, who had no assist yet, by his minutes, and Zico had a goal less
    #[test]
    fn scorers_level_on_goals_are_ranked_by_assists_then_minutes() {
        let mut played = fixture("f1", 5, "2033-03-08", "a", "b", true);
        let result = played.result.as_mut().unwrap();
        result.home_scorers = vec![GoalEvent {
            player_id: "Zico".into(),
            minute: 9,
        }];
        result.report = Some(CompactMatchReport {
            events: vec![CompactMatchEvent {
                minute: 9,
                event_type: "Goal".into(),
                side: "Home".into(),
                player_id: Some("Zico".into()),
                secondary_player_id: Some("Moran".into()),
            }],
            ..Default::default()
        });
        let mut game = game_with(vec![played]);
        game.players = vec![
            scorer("Zico", [5, 0, 400]),
            scorer("Abel", [5, 0, 450]),
            scorer("Moran", [5, 1, 900]),
        ];

        let summary = build_round_summary(&game, &round(&game, "2033-03-08", 5)).unwrap();

        let ranks: Vec<(&str, u32, u32)> = summary
            .top_scorer_delta
            .iter()
            .map(|scorer| {
                (
                    scorer.player_id.as_str(),
                    scorer.previous_rank,
                    scorer.current_rank,
                )
            })
            .collect();
        assert_eq!(ranks, [("Moran", 2, 1), ("Zico", 3, 2), ("Abel", 1, 3)]);
    }
}
