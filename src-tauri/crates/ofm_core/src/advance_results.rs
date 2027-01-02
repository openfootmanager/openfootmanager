//! Collects the match results produced by a single Continue / Skip advance so
//! the UI can show an FM-style day-by-day recap. Scoped to the matches the
//! player cares about: their own competitions plus national-team fixtures.

use crate::game::Game;
use crate::match_outcome::MatchOutcome;
use domain::league::FixtureStatus;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// One finished match surfaced in the post-advance recap.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub struct AdvanceMatchResult {
    pub date: String,
    /// Club competition name; empty for international fixtures.
    pub competition: String,
    pub international: bool,
    pub home_team: String,
    pub away_team: String,
    pub home_goals: u8,
    pub away_goals: u8,
    /// Shootout score for a knockout decided on penalties; `None` otherwise.
    pub home_penalties: Option<u8>,
    pub away_penalties: Option<u8>,
    /// True when the user's club featured (for highlighting).
    pub involves_user: bool,
    /// What the match came to for the user's club, a shootout deciding a level tie; `None` when
    /// the club did not play in it.
    #[serde(default)]
    pub user_result: Option<MatchOutcome>,
}

fn national_team_name(game: &Game, team_id: &str) -> String {
    game.national_teams
        .iter()
        .find(|team| team.id == team_id)
        .map(|team| team.name.clone())
        .unwrap_or_else(|| team_id.to_string())
}

/// Collect every match finished on or after `since_date` in the user's
/// competitions and in national-team fixtures, ordered by date. `since_date` is
/// the clock date captured *before* the advance, so only matches played during
/// this advance are included (earlier results are dated before it; matches
/// scheduled for the new "today" are still pending, not Completed).
pub fn collect_advance_results(game: &Game, since_date: &str) -> Vec<AdvanceMatchResult> {
    let user_team_id = game.manager.team_id.as_deref();
    let mut results = Vec::new();

    for competition in &game.competitions {
        let user_in_competition = user_team_id.is_some_and(|team_id| {
            competition
                .standings
                .iter()
                .any(|entry| entry.team_id == team_id)
                || competition.participant_ids.iter().any(|id| id == team_id)
        });
        let is_wc = crate::world_cup::is_world_cup_competition(competition);
        if !user_in_competition && !is_wc {
            continue;
        }
        for fixture in &competition.fixtures {
            if fixture.status != FixtureStatus::Completed || fixture.date.as_str() < since_date {
                continue;
            }
            let Some(result) = &fixture.result else {
                continue;
            };
            let (home_team, away_team) = if is_wc {
                (
                    national_team_name(game, &fixture.home_team_id),
                    national_team_name(game, &fixture.away_team_id),
                )
            } else {
                (
                    game.team_name_or_id(&fixture.home_team_id),
                    game.team_name_or_id(&fixture.away_team_id),
                )
            };
            // A national team is not the user's club, even one whose id were the same.
            let user_result = user_team_id.filter(|_| !is_wc).and_then(|team_id| {
                MatchOutcome::for_club(
                    team_id,
                    (&fixture.home_team_id, &fixture.away_team_id),
                    (result.home_goals, result.away_goals),
                    (result.home_penalties, result.away_penalties),
                )
            });
            results.push(AdvanceMatchResult {
                date: fixture.date.clone(),
                competition: competition.name.clone(),
                international: is_wc,
                home_team,
                away_team,
                home_goals: result.home_goals,
                away_goals: result.away_goals,
                home_penalties: result.home_penalties,
                away_penalties: result.away_penalties,
                involves_user: user_result.is_some(),
                user_result,
            });
        }
    }

    for national_team in &game.national_teams {
        for fixture in &national_team.fixtures {
            if fixture.status != FixtureStatus::Completed || fixture.date.as_str() < since_date {
                continue;
            }
            let Some(result) = &fixture.result else {
                continue;
            };
            results.push(AdvanceMatchResult {
                date: fixture.date.clone(),
                competition: String::new(),
                international: true,
                home_team: national_team_name(game, &fixture.home_team_id),
                away_team: national_team_name(game, &fixture.away_team_id),
                home_goals: result.home_goals,
                away_goals: result.away_goals,
                home_penalties: result.home_penalties,
                away_penalties: result.away_penalties,
                involves_user: false,
                user_result: None,
            });
        }
    }

    results.sort_by(|left, right| left.date.cmp(&right.date));
    results
}

#[cfg(test)]
mod tests {
    use super::collect_advance_results;
    use crate::clock::GameClock;
    use crate::game::Game;
    use crate::match_outcome::MatchOutcome;
    use domain::date::Day;
    use domain::league::{
        CompetitionScope, CompetitionType, Fixture, FixtureCompetition, FixtureStatus, League,
        MatchResult, StandingEntry,
    };
    use domain::manager::Manager;
    use domain::national_team::NationalTeam;
    use domain::team::Team;

    fn team(id: &str) -> Team {
        Team::new(
            id.to_string(),
            format!("{id} FC"),
            id.to_uppercase(),
            "England".to_string(),
            "Town".to_string(),
            "Ground".to_string(),
            20_000,
        )
    }

    fn completed(id: &str, date: &str, home: &str, away: &str, hg: u8, ag: u8) -> Fixture {
        Fixture {
            postponement: None,
            id: id.to_string(),
            competition_id: "comp".to_string(),
            matchday: 1,
            date: date.to_string(),
            home_team_id: home.to_string(),
            away_team_id: away.to_string(),
            competition: FixtureCompetition::League,
            status: FixtureStatus::Completed,
            result: Some(MatchResult {
                home_goals: hg,
                away_goals: ag,
                home_scorers: Vec::new(),
                away_scorers: Vec::new(),
                report: None,
                home_penalties: None,
                away_penalties: None,
                expected_points: None,
                unplayed: None,
            }),
        }
    }

    fn game_with_user_competition() -> Game {
        let clock = GameClock::new(Day::from_ymd(2026, 8, 11).unwrap().noon());
        let mut manager = Manager::new(
            "mgr".to_string(),
            "A".to_string(),
            "B".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("home".to_string());
        let mut game = Game::new(
            clock,
            manager,
            vec![team("home"), team("away"), team("x"), team("y")],
            vec![],
            vec![],
            vec![],
        );
        game.competitions = vec![League {
            id: "comp".to_string(),
            name: "Test League".to_string(),
            season: 2026,
            participant_ids: vec![
                "home".to_string(),
                "away".to_string(),
                "x".to_string(),
                "y".to_string(),
            ],
            fixtures: vec![
                // Played before this advance — excluded by since_date.
                completed("old", "2026-08-08", "home", "away", 1, 0),
                // Played during this advance.
                completed("u", "2026-08-10", "home", "x", 2, 1),
                completed("o", "2026-08-10", "away", "y", 0, 0),
            ],
            standings: vec![
                StandingEntry::new("home".to_string()),
                StandingEntry::new("away".to_string()),
            ],
            ..League::default()
        }];
        game
    }

    #[test]
    fn collects_only_results_from_this_advance_and_flags_user_match() {
        let game = game_with_user_competition();

        let results = collect_advance_results(&game, "2026-08-10");

        assert_eq!(results.len(), 2, "older result must be excluded");
        let user_match = results
            .iter()
            .find(|r| r.involves_user)
            .expect("user's match should be present");
        assert_eq!(user_match.home_team, "home FC");
        assert_eq!((user_match.home_goals, user_match.away_goals), (2, 1));
        assert!(results.iter().all(|r| !r.international));
    }

    /// Given the user's club played during this advance, and two other clubs in its league did too
    /// When the advance's results are collected
    /// Then only the user's match is flagged as theirs
    #[test]
    fn only_the_user_clubs_match_is_flagged_as_theirs() {
        let game = game_with_user_competition();

        let results = collect_advance_results(&game, "2026-08-10");

        let mut flags: Vec<(String, String, bool)> = results
            .iter()
            .map(|r| (r.home_team.clone(), r.away_team.clone(), r.involves_user))
            .collect();
        flags.sort();
        assert_eq!(
            flags,
            vec![
                ("away FC".to_string(), "y FC".to_string(), false),
                ("home FC".to_string(), "x FC".to_string(), true),
            ]
        );
    }

    /// What the recap says of the user's cup tie, level at 1-1 and decided by `penalties`, and of the
    /// match between two other clubs beside it.
    fn recap_of_a_shootout(penalties: (u8, u8)) -> Vec<(String, Option<MatchOutcome>)> {
        let mut game = game_with_user_competition();
        game.competitions[0].fixtures[1].result = Some(MatchResult {
            home_goals: 1,
            away_goals: 1,
            home_penalties: Some(penalties.0),
            away_penalties: Some(penalties.1),
            ..MatchResult::default()
        });
        collect_advance_results(&game, "2026-08-10")
            .into_iter()
            .map(|result| (result.home_team, result.user_result))
            .collect()
    }

    /// Given a level cup tie of the user's club, lost 3-4 on penalties during this advance
    /// When the advance's results are collected
    /// Then the recap is told it was lost, and nothing about the match between two other clubs
    #[test]
    fn a_tie_lost_on_penalties_is_lost_in_the_recap() {
        assert_eq!(
            recap_of_a_shootout((3, 4)),
            vec![
                ("home FC".to_string(), Some(MatchOutcome::Loss)),
                ("away FC".to_string(), None)
            ]
        );
    }

    /// Given a level cup tie of the user's club, won 5-4 on penalties during this advance
    /// When the advance's results are collected
    /// Then the recap is told it was won, and nothing about the match between two other clubs
    #[test]
    fn a_tie_won_on_penalties_is_won_in_the_recap() {
        assert_eq!(
            recap_of_a_shootout((5, 4)),
            vec![
                ("home FC".to_string(), Some(MatchOutcome::Win)),
                ("away FC".to_string(), None)
            ]
        );
    }

    /// Given the user's club entered in a cup that keeps no table, and a cup tie it played during
    ///       this advance
    /// When the advance's results are collected
    /// Then the tie is in the recap: being entered is enough, a table is not required
    #[test]
    fn a_competition_the_user_is_entered_in_without_a_table_is_still_recapped() {
        let mut game = game_with_user_competition();
        game.competitions[0].standings.clear();

        let results = collect_advance_results(&game, "2026-08-10");

        assert_eq!(results.len(), 2);
    }

    #[test]
    fn ignores_competitions_the_user_is_not_in() {
        let mut game = game_with_user_competition();
        game.manager.team_id = Some("unaffiliated".to_string());

        let results = collect_advance_results(&game, "2026-08-10");

        assert!(results.is_empty());
    }

    fn wc_fixture(id: &str, date: &str, home: &str, away: &str, hg: u8, ag: u8) -> Fixture {
        Fixture {
            postponement: None,
            id: id.to_string(),
            competition_id: "wc-2026".to_string(),
            matchday: 1,
            date: date.to_string(),
            home_team_id: home.to_string(),
            away_team_id: away.to_string(),
            competition: FixtureCompetition::InternationalNation,
            status: FixtureStatus::Completed,
            result: Some(MatchResult {
                home_goals: hg,
                away_goals: ag,
                home_scorers: Vec::new(),
                away_scorers: Vec::new(),
                report: None,
                home_penalties: None,
                away_penalties: None,
                expected_points: None,
                unplayed: None,
            }),
        }
    }

    fn game_with_wc() -> Game {
        let clock = GameClock::new(Day::from_ymd(2026, 7, 15).unwrap().noon());
        let manager = Manager::new(
            "mgr".to_string(),
            "A".to_string(),
            "B".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        let mut game = Game::new(clock, manager, vec![], vec![], vec![], vec![]);
        game.national_teams = vec![
            NationalTeam::new(
                "nt-bra".to_string(),
                "Brazil".to_string(),
                "BR".to_string(),
                None,
            ),
            NationalTeam::new(
                "nt-ger".to_string(),
                "Germany".to_string(),
                "DE".to_string(),
                None,
            ),
        ];
        let mut wc = League::new(
            "wc-2026".to_string(),
            "World Cup 2026".to_string(),
            2026,
            &[],
        );
        wc.kind = CompetitionType::InternationalNation;
        wc.scope = CompetitionScope::International;
        wc.fixtures = vec![
            wc_fixture("g1", "2026-06-15", "nt-bra", "nt-ger", 2, 1),
            wc_fixture("g2", "2026-06-10", "nt-ger", "nt-bra", 1, 3),
        ];
        game.competitions = vec![wc];
        game
    }

    #[test]
    fn includes_wc_fixtures_as_international() {
        let game = game_with_wc();

        let results = collect_advance_results(&game, "2026-06-12");

        assert_eq!(results.len(), 1, "only fixture on or after since_date");
        let r = &results[0];
        assert!(r.international);
        assert_eq!(r.competition, "World Cup 2026");
        assert_eq!(r.home_team, "Brazil");
        assert_eq!(r.away_team, "Germany");
        assert_eq!((r.home_goals, r.away_goals), (2, 1));
        assert!(!r.involves_user);
    }

    #[test]
    fn wc_fixtures_excluded_before_since_date() {
        let game = game_with_wc();

        let results = collect_advance_results(&game, "2026-06-20");

        assert!(results.is_empty());
    }

    /// Given a national team's own fixtures, played the day before this advance began, on its
    ///       first day and after it, and one still to be played
    /// When the advance's results are collected
    /// Then the ones played on the first day and after are listed, and nothing else
    #[test]
    fn includes_national_team_results_from_this_advance_only() {
        let mut game = game_with_wc();
        game.competitions.clear();
        let mut unplayed = wc_fixture("later", "2026-06-20", "nt-bra", "nt-ger", 0, 0);
        unplayed.status = FixtureStatus::Scheduled;
        unplayed.result = None;
        game.national_teams[0].fixtures = vec![
            wc_fixture("before", "2026-06-11", "nt-bra", "nt-ger", 1, 0),
            wc_fixture("on", "2026-06-12", "nt-bra", "nt-ger", 2, 0),
            wc_fixture("after", "2026-06-14", "nt-ger", "nt-bra", 3, 0),
            unplayed,
        ];

        let results = collect_advance_results(&game, "2026-06-12");

        assert_eq!(
            results.iter().map(|r| r.date.as_str()).collect::<Vec<_>>(),
            vec!["2026-06-12", "2026-06-14"]
        );
    }

    #[test]
    fn carries_penalty_shootout_scores() {
        let mut game = game_with_wc();
        let wc = &mut game.competitions[0];
        let mut knockout = wc_fixture("ko", "2026-07-10", "nt-bra", "nt-ger", 1, 1);
        if let Some(result) = knockout.result.as_mut() {
            result.home_penalties = Some(4);
            result.away_penalties = Some(2);
        }
        wc.fixtures = vec![knockout];

        let results = collect_advance_results(&game, "2026-07-01");

        assert_eq!(results.len(), 1);
        assert_eq!(results[0].home_penalties, Some(4));
        assert_eq!(results[0].away_penalties, Some(2));
    }
}
