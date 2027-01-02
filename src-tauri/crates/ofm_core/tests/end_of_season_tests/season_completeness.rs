//! When a season counts as over.

use super::*;
use ofm_core::end_of_season::expected_fixture_count;

#[test]
fn season_not_complete_while_another_division_is_unfinished() {
    let mut game = make_completed_season_game();
    game.teams.push(make_team("team3", "Third FC"));
    game.teams.push(make_team("team4", "Fourth FC"));

    // div1 (the primary) is fully played; div2 still has a scheduled fixture.
    //
    // div1 must name its participants and its country, or the user is not found
    // in any league and this exercises the unknown-user fallback below instead
    // of the gate it claims to test.
    let mut div1 = game.league.clone().unwrap();
    div1.participant_ids = vec!["team1".to_string(), "team2".to_string()];
    div1.country_id = Some("ENG".to_string());
    let mut div2 = League {
        id: "eng-2".to_string(),
        name: "ENG Second Division".to_string(),
        country_id: Some("ENG".to_string()),
        priority: 1,
        season: 1,
        participant_ids: vec!["team3".to_string(), "team4".to_string()],
        fixtures: vec![
            make_completed_fixture("d2f1", "team3", "team4", 3, 0),
            make_completed_fixture("d2f2", "team4", "team3", 0, 1),
        ],
        standings: vec![
            make_standing("team3", 2, 0, 0, 4, 0),
            make_standing("team4", 0, 0, 2, 0, 4),
        ],
        ..Default::default()
    };
    div2.fixtures[1].status = FixtureStatus::Scheduled;
    div2.fixtures[1].result = None;
    // Dated ahead of the clock, so the day loop can still reach it. A fixture
    // the clock has already passed is stale, not pending, and deliberately does
    // not hold the season open.
    div2.fixtures[1].date = "2026-06-10".to_string();
    game.competitions = vec![div1, div2];

    assert!(
        !is_season_complete(&game),
        "season must wait for every division, not just the primary league"
    );

    // Finish the second division and the season completes.
    game.competitions[1].fixtures[1].status = FixtureStatus::Completed;
    game.competitions[1].fixtures[1].result = Some(MatchResult {
        home_goals: 0,
        away_goals: 1,
        home_scorers: vec![],
        away_scorers: vec![],
        report: None,
        home_penalties: None,
        away_penalties: None,
        expected_points: None,
        unplayed: None,
    });
    assert!(is_season_complete(&game));
}

// ---------------------------------------------------------------------------
// is_season_complete
// ---------------------------------------------------------------------------

#[test]
fn expected_fixture_count_covers_odd_team_counts() {
    // Each leg is n * (n - 1) / 2 fixtures; odd leagues play it out with byes.
    assert_eq!(expected_fixture_count(4, 2), Some(12));
    assert_eq!(expected_fixture_count(5, 2), Some(20));
    assert_eq!(expected_fixture_count(4, 1), Some(6));
    assert_eq!(expected_fixture_count(5, 1), Some(10));
    assert_eq!(expected_fixture_count(1, 2), None);
}

fn league_fixture_count(game: &Game) -> usize {
    game.league
        .as_ref()
        .unwrap()
        .fixtures
        .iter()
        .filter(|fixture| fixture.counts_for_league_standings())
        .count()
}

/// Given the user's league authored as a single round robin of four clubs, all six fixtures
/// played; when the season's end is checked and the season advanced; then it is complete and
/// the career moves on (#1177: it waited for twelve fixtures that would never exist).
#[test]
fn a_single_round_robin_league_completes_when_every_fixture_is_played() {
    let mut game = single_round_robin_season_game(Some(1));
    assert_eq!(league_fixture_count(&game), 6);

    assert!(is_season_complete(&game));
    assert!(advance_to_next_season(&mut game).is_ok());
}

/// Given a finished single round robin; when the season rolls over; then the next season is
/// scheduled as a single round robin again, not a double one.
#[test]
fn a_single_round_robin_league_is_rescheduled_as_a_single_round_robin() {
    let mut game = single_round_robin_season_game(Some(1));

    advance_to_next_season(&mut game).expect("the season should roll over");

    assert_eq!(league_fixture_count(&game), 6);
}

/// Given a league with no stored legs (no calendar) holding one leg's fixtures, all played, as a
/// save from before the legs were stored has it; when its season's end is checked as it stands, it
/// is not complete: the default is the double round robin. When the load path gives it its
/// calendar, as loading that save does; then the fixtures prove it single, the season is complete,
/// and it comes back as a single round robin (#1177).
#[test]
fn a_save_from_before_stored_legs_proves_a_single_round_robin_on_load() {
    let mut game = round_robin_season_game(4, 1, None, true);
    assert!(!is_season_complete(&game));

    for league in game.competitions.iter_mut().chain(game.league.as_mut()) {
        ofm_core::calendar_identity::ensure_competition_calendar(league);
    }
    assert_eq!(
        game.competitions[0].calendar.as_ref().unwrap().league_legs,
        Some(1)
    );

    assert!(is_season_complete(&game));
    advance_to_next_season(&mut game).expect("the season should roll over");
    let league = &game.competitions[0];
    assert_eq!(
        league
            .fixtures
            .iter()
            .filter(|fixture| fixture.counts_for_league_standings())
            .count(),
        6
    );
}

/// Given a save from before the authored legs were stored, whose league holds a double round
/// robin's twelve fixtures with one still to play; when the load path gives it its calendar and
/// the season's end is checked; then its legs stay unknown, it is not complete, and once all
/// twelve are played it rolls over into twelve again.
#[test]
fn a_league_with_no_stored_legs_and_a_double_round_robin_needs_all_of_it() {
    let mut game = round_robin_season_game(4, 2, None, false);
    if let Some(league) = game.league.as_mut() {
        ofm_core::calendar_identity::ensure_competition_calendar(league);
    }
    assert_eq!(
        game.league
            .as_ref()
            .unwrap()
            .calendar
            .as_ref()
            .unwrap()
            .league_legs,
        None
    );
    let last = game.league.as_ref().unwrap().fixtures.len() - 1;
    game.league.as_mut().unwrap().fixtures[last].status = FixtureStatus::Scheduled;
    assert!(!is_season_complete(&game));

    game.league.as_mut().unwrap().fixtures[last].status = FixtureStatus::Completed;
    assert!(is_season_complete(&game));
    advance_to_next_season(&mut game).expect("the season should roll over");
    assert_eq!(league_fixture_count(&game), 12);
}

/// Given a five-club single round robin (each club has a bye) stored as `legs: 1`, held in the
/// world's competitions as every new career's league is; when the season's end is checked and it
/// rolls over; then it is complete and its ten fixtures come back as ten.
#[test]
fn a_single_round_robin_in_the_worlds_competitions_completes_with_an_odd_field() {
    let mut game = round_robin_season_game(5, 1, Some(1), true);
    assert_eq!(league_fixture_count(&game), 10);

    assert!(is_season_complete(&game));
    advance_to_next_season(&mut game).expect("the season should roll over");
    let league = &game.competitions[0];
    assert_eq!(
        league
            .fixtures
            .iter()
            .filter(|fixture| fixture.counts_for_league_standings())
            .count(),
        10
    );
}

#[test]
fn season_complete_when_all_fixtures_completed() {
    let game = make_completed_season_game();
    assert!(is_season_complete(&game));
}

#[test]
fn season_not_complete_with_scheduled_fixtures() {
    // One of the two league fixtures is still Scheduled.
    // has_full_schedule returns true (2 == 2), but .all(Completed) returns false.
    let mut game = make_completed_season_game();
    if let Some(league) = &mut game.league {
        league.fixtures[1].status = FixtureStatus::Scheduled;
        league.fixtures[1].result = None;
    }
    assert!(!is_season_complete(&game));
}

#[test]
fn season_not_complete_with_no_league() {
    let mut game = make_completed_season_game();
    game.league = None;
    assert!(!is_season_complete(&game));
}

#[test]
fn season_not_complete_with_empty_fixtures() {
    let mut game = make_completed_season_game();
    if let Some(league) = &mut game.league {
        league.fixtures.clear();
    }
    assert!(!is_season_complete(&game));
}

#[test]
fn season_not_complete_with_truncated_completed_fixture_list() {
    let mut game = make_completed_season_game();
    game.teams.push(make_team("team3", "Third FC"));
    game.teams.push(make_team("team4", "Fourth FC"));

    if let Some(league) = &mut game.league {
        league.standings = vec![
            make_standing("team1", 1, 0, 0, 2, 0),
            make_standing("team4", 1, 0, 0, 1, 0),
            make_standing("team3", 0, 0, 1, 0, 1),
            make_standing("team2", 0, 0, 1, 0, 2),
        ];
        league.fixtures = vec![
            Fixture {
                id: "f1".to_string(),
                matchday: 1,
                date: "2026-08-01".to_string(),
                home_team_id: "team1".to_string(),
                away_team_id: "team2".to_string(),
                competition: FixtureCompetition::League,
                status: FixtureStatus::Completed,
                result: Some(MatchResult {
                    home_goals: 2,
                    away_goals: 0,
                    home_scorers: vec![],
                    away_scorers: vec![],
                    report: None,
                    home_penalties: None,
                    away_penalties: None,
                    expected_points: None,
                    unplayed: None,
                }),
                ..Default::default()
            },
            Fixture {
                id: "f2".to_string(),
                matchday: 1,
                date: "2026-08-01".to_string(),
                home_team_id: "team3".to_string(),
                away_team_id: "team4".to_string(),
                competition: FixtureCompetition::League,
                status: FixtureStatus::Completed,
                result: Some(MatchResult {
                    home_goals: 0,
                    away_goals: 1,
                    home_scorers: vec![],
                    away_scorers: vec![],
                    report: None,
                    home_penalties: None,
                    away_penalties: None,
                    expected_points: None,
                    unplayed: None,
                }),
                ..Default::default()
            },
        ];
    }

    assert!(
        !is_season_complete(&game),
        "A truncated fixture list must not count as a completed season"
    );
}

// ---------------------------------------------------------------------------
// is_season_complete — season not started guard
// ---------------------------------------------------------------------------

#[test]
fn season_not_complete_when_no_matches_played() {
    // Full schedule exists but all fixtures are still Scheduled (preseason state).
    // is_season_complete must return false — we must not trigger end-of-season
    // processing before the campaign has even begun.
    let mut game = make_completed_season_game();
    if let Some(league) = &mut game.league {
        for fixture in &mut league.fixtures {
            fixture.status = FixtureStatus::Scheduled;
            fixture.result = None;
        }
        for standing in &mut league.standings {
            *standing = StandingEntry::new(standing.team_id.clone());
        }
    }
    assert!(
        !is_season_complete(&game),
        "Season with no matches played must not be considered complete"
    );
}
