//! The expectation each league match kicks off with reaches its stored result and its boards by
//! every route a match is played: the turn's sweep of an active competition, and the user's
//! unwatched match (#1509). The watched match's route is pinned in the app's `finish_live_match`
//! tests.

use domain::league::{ExpectedPoints, Fixture, MatchResult};
use domain::manager::Manager;
use ofm_core::game::Game;
use ofm_core::matchday;

use super::fixtures::open_stint;
use super::user_matchday::game_before_the_users_match;

/// [`game_before_the_users_match`], with every board at 50 on an open stint: the user's at team1
/// (stint 1), and AI managers at team2, team5 and team6 (stints 2, 5 and 6).
fn game_with_every_board_on_a_stint() -> Game {
    let mut game = game_before_the_users_match();
    game.manager.satisfaction = 50;
    let user_id = game.manager.id.clone();
    open_stint(&mut game, 1, &user_id, "team1");
    for (stint, club) in [(2, "team2"), (5, "team5"), (6, "team6")] {
        let mut manager = Manager::new(
            format!("{club}-manager"),
            "AI".into(),
            "Manager".into(),
            "1975-01-01".into(),
            "England".into(),
        );
        manager.hire(club.to_string());
        manager.satisfaction = 50;
        game.managers.push(manager);
        open_stint(&mut game, stint, &format!("{club}-manager"), club);
    }
    game
}

fn stored(game: &Game, fixture_id: &str) -> (Fixture, MatchResult, ExpectedPoints) {
    let fixture = game.competitions[0]
        .fixtures
        .iter()
        .find(|fixture| fixture.id == fixture_id)
        .expect("the fixture")
        .clone();
    let result = fixture.result.clone().expect("the fixture was played");
    let expected = result
        .expected_points
        .clone()
        .expect("the result keeps the expectation it kicked off with");
    (fixture, result, expected)
}

/// Where a board at 50 stands after one league match: 1.25 satisfaction per point above or below
/// what its side was expected to take, rounded.
fn board_after(scored: u8, conceded: u8, expected: f64) -> u8 {
    let taken = f64::from(domain::league::league_points(scored, conceded));
    (50.0 + (1.25 * (taken - expected)).round()).clamp(0.0, 100.0) as u8
}

fn satisfaction_of(game: &Game, manager_id: &str) -> u8 {
    if game.manager.id == manager_id {
        return game.manager.satisfaction;
    }
    game.managers
        .iter()
        .find(|manager| manager.id == manager_id)
        .map(|manager| manager.satisfaction)
        .expect("the manager")
}

/// Given an active league whose round has a match between two AI clubs, each manager on an open
///       board stint with the board at 50
/// When the day is played
/// Then that match's stored result keeps the expectation it kicked off with, naming both stints,
///      and each board stands where that expectation and the result put it
#[test]
fn an_ai_match_the_turn_plays_keeps_its_kick_off_expectation_and_moves_both_boards() {
    let mut game = game_with_every_board_on_a_stint();

    ofm_core::turn::process_day(&mut game);

    let (_, result, expected) = stored(&game, "fix1b");
    assert_eq!(
        (expected.home_stint, expected.away_stint),
        (Some(5), Some(6))
    );
    assert_eq!(
        (
            satisfaction_of(&game, "team5-manager"),
            satisfaction_of(&game, "team6-manager"),
        ),
        (
            board_after(result.home_goals, result.away_goals, expected.home),
            board_after(result.away_goals, result.home_goals, expected.away),
        ),
        "{}-{}",
        result.home_goals,
        result.away_goals
    );
}

/// Given the user's league match, unwatched, against an AI club, each manager on an open board
///       stint with the board at 50
/// When the user's match day is played
/// Then the user's stored result keeps the expectation the session kicked off with, naming both
///      stints, and each board stands where that expectation and the result put it
#[test]
fn the_users_unwatched_match_keeps_its_kick_off_expectation_and_moves_both_boards() {
    let mut game = game_with_every_board_on_a_stint();
    let user_id = game.manager.id.clone();

    matchday::play_user_matchday_with_capture(&mut game, Some(0), 0, &mut |_| {})
        .expect("the user's matchday is played");

    let (_, result, expected) = stored(&game, "fix1");
    assert_eq!(
        (expected.home_stint, expected.away_stint),
        (Some(1), Some(2))
    );
    assert_eq!(
        (
            satisfaction_of(&game, &user_id),
            satisfaction_of(&game, "team2-manager"),
        ),
        (
            board_after(result.home_goals, result.away_goals, expected.home),
            board_after(result.away_goals, result.home_goals, expected.away),
        ),
        "{}-{}",
        result.home_goals,
        result.away_goals
    );
}
