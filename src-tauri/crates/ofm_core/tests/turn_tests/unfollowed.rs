//! A match in a competition the player does not follow is played like any other (#806). It is only
//! kept out of the news.

use chrono::Duration;
use domain::league::{Fixture, FixtureStatus, MatchResult, UnplayedReason};
use ofm_core::game::Game;
use ofm_core::{matchday, turn};
use serde_json::{Value, json};

use super::live_match_day::game_with_a_second_competition;
use super::user_matchday::game_before_the_users_match;

const REPORT: &str = "report_fix2";
const ROUNDUP: &str = "roundup_league2_2025-06-15";
const STANDINGS: &str = "standings_league2_2025-06-15";

/// The user's own league, followed, and another with a match today, not followed.
fn game_with_an_unfollowed_match_today() -> Game {
    let mut game = game_with_a_second_competition();
    game.active_competition_ids = vec!["league1".to_string()];
    game
}

fn unfollowed_result(game: &Game) -> MatchResult {
    let league = game
        .competitions
        .iter()
        .find(|competition| competition.id == "league2")
        .expect("the unfollowed league");
    assert_eq!(league.fixtures[0].status, FixtureStatus::Completed);
    league.fixtures[0].result.clone().expect("a result")
}

fn appearances_at(game: &Game, team_id: &str) -> u32 {
    game.players
        .iter()
        .filter(|player| player.team_id.as_deref() == Some(team_id))
        .map(|player| player.stats.appearances)
        .sum()
}

fn assert_the_unfollowed_match_was_played(game: &Game) {
    assert!(unfollowed_result(game).report.is_some(), "a match report");
    for club in ["team3", "team4"] {
        assert!(appearances_at(game, club) >= 11, "{club}'s eleven appeared");
    }
}

fn has_article(game: &Game, id: &str) -> bool {
    game.news.iter().any(|article| article.id == id)
}

/// Given a match today in a league the player does not follow
/// When the day is processed
/// Then the match has a report and its players their appearances
#[test]
fn an_unfollowed_match_is_played_on_an_ordinary_day() {
    let mut game = game_with_an_unfollowed_match_today();

    turn::process_day(&mut game);

    assert_the_unfollowed_match_was_played(&game);
}

/// Given a match today in a league the player does not follow
/// When the player finishes a match of his own
/// Then the other match has a report and its players their appearances
#[test]
fn an_unfollowed_match_is_played_on_the_day_of_the_users_own() {
    let mut game = game_with_an_unfollowed_match_today();

    turn::finish_live_match_day(&mut game);

    assert_the_unfollowed_match_was_played(&game);
}

/// Given a match today in a league the player does not follow
/// When the day is processed
/// Then the news carries no report, round-up or table of it
#[test]
fn an_unfollowed_match_makes_no_news() {
    let mut game = game_with_an_unfollowed_match_today();

    turn::process_day(&mut game);

    assert!(unfollowed_result(&game).report.is_some());
    for id in [REPORT, ROUNDUP, STANDINGS] {
        assert!(!has_article(&game, id), "{id}");
    }
}

/// Given the same match in a league the player follows
/// When the day is processed
/// Then the news carries its report, round-up and table
#[test]
fn a_followed_match_makes_the_news() {
    let mut game = game_with_an_unfollowed_match_today();
    game.active_competition_ids.push("league2".to_string());

    turn::process_day(&mut game);

    for id in [REPORT, ROUNDUP, STANDINGS] {
        assert!(has_article(&game, id), "{id}");
    }
}

/// Both clubs of the second league with four draws behind them, before Sunday's match between them:
/// whoever does not lose it is five unbeaten on Monday.
fn game_with_long_runs_in_the_second_league() -> Game {
    let mut game = game_with_an_unfollowed_match_today();
    let league = game
        .competitions
        .iter_mut()
        .find(|competition| competition.id == "league2")
        .expect("the second league");
    for day in ["2025-05-18", "2025-05-25", "2025-06-01", "2025-06-08"] {
        league.fixtures.push(Fixture {
            id: format!("draw-{day}"),
            date: day.to_string(),
            home_team_id: "team3".to_string(),
            away_team_id: "team4".to_string(),
            status: FixtureStatus::Completed,
            result: Some(MatchResult::default()),
            ..Fixture::default()
        });
    }
    game
}

fn unbeaten_runs_in_the_news(game: &Game) -> usize {
    game.news
        .iter()
        .filter(|article| article.id.starts_with("storyline_unbeaten_streak_"))
        .count()
}

/// Given a club five matches unbeaten in a league the player does not follow
/// When the week turns
/// Then Monday's news does not carry the run
#[test]
fn an_unfollowed_clubs_unbeaten_run_stays_out_of_mondays_news() {
    let mut game = game_with_long_runs_in_the_second_league();

    turn::process_day(&mut game);
    turn::process_day(&mut game);

    assert_eq!(unbeaten_runs_in_the_news(&game), 0);
}

/// Given the same run in a league the player follows
/// When the week turns
/// Then Monday's news carries it
#[test]
fn a_followed_clubs_unbeaten_run_makes_mondays_news() {
    let mut game = game_with_long_runs_in_the_second_league();
    game.active_competition_ids.push("league2".to_string());

    turn::process_day(&mut game);
    turn::process_day(&mut game);

    assert_eq!(unbeaten_runs_in_the_news(&game), 1);
}

const DAYS_COMPARED: i64 = 8;

/// A game on the user's match day, with a second league playing the same day, and a return match of
/// each fixture five days later.
fn game_with_two_match_days_in_two_leagues() -> Game {
    let mut game = game_before_the_users_match();
    let later = (game.clock.current_date + Duration::days(5))
        .format("%Y-%m-%d")
        .to_string();
    for competition in &mut game.competitions {
        let returns: Vec<Fixture> = competition
            .fixtures
            .iter()
            .filter(|fixture| fixture.status == FixtureStatus::Scheduled)
            .map(|fixture| Fixture {
                id: format!("{}-return", fixture.id),
                matchday: fixture.matchday + 1,
                date: later.clone(),
                home_team_id: fixture.away_team_id.clone(),
                away_team_id: fixture.home_team_id.clone(),
                ..fixture.clone()
            })
            .collect();
        competition.fixtures.extend(returns);
    }
    game.league = Some(game.competitions[0].clone());
    game
}

/// Plays the days of [`DAYS_COMPARED`] following `followed`, the user's own matches through the
/// live path, and gives the game with the rows its matches handed to the stats.
fn played_following(followed: &[&str]) -> (Game, Vec<Value>) {
    let mut game = game_with_two_match_days_in_two_leagues();
    game.active_competition_ids = followed.iter().map(|id| id.to_string()).collect();
    let mut rows = Vec::new();
    let mut live_days = 0;
    for _ in 0..DAYS_COMPARED {
        let today = game.clock.current_date.format("%Y-%m-%d").to_string();
        let mut keep = |mut stats: domain::stats::StatsState| {
            // A match's rows are written in no fixed order.
            stats
                .player_matches
                .sort_by_key(|row| (row.fixture_id.clone(), row.player_id.clone()));
            rows.push(serde_json::to_value(stats).expect("the rows are written"));
        };
        match game.scheduled_user_fixture_on(&today) {
            Some((competition, fixture)) => {
                live_days += 1;
                matchday::play_user_matchday_with_capture(
                    &mut game,
                    competition,
                    fixture,
                    &mut keep,
                )
                .expect("the user's match is played");
            }
            None => turn::process_day_with_capture(&mut game, &mut keep),
        }
    }
    assert_eq!(live_days, 2, "both of the user's matches were played live");
    (game, rows)
}

/// What the football left behind: every result with its report, every table, and every player and
/// club as they stand (statistics, condition, injuries, morale, form).
fn football_of(game: &Game) -> Value {
    let competitions: Vec<Value> = game
        .competitions
        .iter()
        .map(|competition| {
            json!({
                "id": competition.id,
                "fixtures": competition.fixtures,
                "standings": competition.standings,
            })
        })
        .collect();
    json!({
        "competitions": competitions,
        "players": game.players,
        "teams": game.teams,
    })
}

/// The first place two values differ, so a failure names it instead of printing two worlds.
fn first_difference(left: &Value, right: &Value, path: &str) -> Option<String> {
    match (left, right) {
        (Value::Object(a), Value::Object(b)) if a.len() == b.len() => {
            a.iter().find_map(|(k, v)| {
                first_difference(v, b.get(k).unwrap_or(&Value::Null), &format!("{path}.{k}"))
            })
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => a
            .iter()
            .zip(b)
            .enumerate()
            .find_map(|(i, (x, y))| first_difference(x, y, &format!("{path}[{i}]"))),
        _ => (left != right).then(|| format!("{path}: {left} against {right}")),
    }
}

/// Given one world, and careers that follow both its leagues, only the user's, or only the other
/// When each plays the same eight days, two of them with a match of the user's own
/// Then the football is the same to the last value, and only the news differs
#[test]
fn following_changes_the_news_and_nothing_of_the_football() {
    let (both, rows_of_both) = played_following(&["league1", "league2"]);
    let every_match_has_a_report = both
        .competitions
        .iter()
        .flat_map(|competition| &competition.fixtures)
        .all(|fixture| {
            fixture
                .result
                .as_ref()
                .is_some_and(|result| result.report.is_some())
        });
    assert!(every_match_has_a_report, "there is football to compare");
    assert!(has_article(&both, "report_fix1") && has_article(&both, REPORT));

    for (followed, left_out) in [("league1", REPORT), ("league2", "report_fix1")] {
        let (one, rows) = played_following(&[followed]);

        let football = first_difference(&football_of(&both), &football_of(&one), "game");
        assert_eq!(football, None, "following only {followed}");
        let captured = first_difference(&json!(rows_of_both), &json!(rows), "rows");
        assert_eq!(captured, None, "following only {followed}");
        assert!(!has_article(&one, left_out), "{left_out} is not news");
    }
}

/// `game`'s day played with nobody left at `without_players` and no free agent to sign.
fn day_with_nobody_at(without_players: &[&str], mut game: Game) -> Game {
    game.players.retain(|player| {
        player
            .team_id
            .as_deref()
            .is_none_or(|club| !without_players.contains(&club))
    });
    turn::process_day(&mut game);
    game
}

fn assert_forfeited(game: &Game, score: (u8, u8)) {
    let result = unfollowed_result(game);
    assert_eq!((result.home_goals, result.away_goals), score);
    assert!(result.report.is_none());
    assert_eq!(result.unplayed, Some(UnplayedReason::NoSideToField));
}

/// The club's points and goal difference in the second league's table.
fn unfollowed_row(game: &Game, club: &str) -> (u32, i32) {
    game.competitions
        .iter()
        .find(|competition| competition.id == "league2")
        .and_then(|league| league.standings.iter().find(|row| row.team_id == club))
        .map(|row| (row.points, row.goal_difference()))
        .expect("the club's row in the table")
}

/// Given a match today whose home side has nobody left
/// When the day is processed
/// Then the away side is given a 3-0 win, in the table too, and the result says why
#[test]
fn a_home_side_with_nobody_to_field_forfeits() {
    let game = day_with_nobody_at(&["team3"], game_with_an_unfollowed_match_today());

    assert_forfeited(&game, (0, 3));
    assert_eq!(unfollowed_row(&game, "team3"), (0, -3));
    assert_eq!(unfollowed_row(&game, "team4"), (3, 3));
}

/// Given a match today whose away side has nobody left
/// When the day is processed
/// Then the home side is given a 3-0 win, in the table too
#[test]
fn an_away_side_with_nobody_to_field_forfeits() {
    let game = day_with_nobody_at(&["team4"], game_with_an_unfollowed_match_today());

    assert_forfeited(&game, (3, 0));
    assert_eq!(unfollowed_row(&game, "team3"), (3, 3));
    assert_eq!(unfollowed_row(&game, "team4"), (0, -3));
}

/// Given a match today neither side has anybody left for
/// When the day is processed
/// Then it is a goalless draw, and the day still finishes
#[test]
fn a_match_neither_side_can_play_is_a_goalless_draw() {
    let game = day_with_nobody_at(&["team3", "team4"], game_with_an_unfollowed_match_today());

    assert_forfeited(&game, (0, 0));
    assert_eq!(unfollowed_row(&game, "team3"), (1, 0));
    assert_eq!(unfollowed_row(&game, "team4"), (1, 0));
}

/// Given a match a side has nobody for, in a league the player follows
/// When the day is processed
/// Then the round-up and the table carry it, and there is no match report of a match not played
#[test]
fn a_followed_leagues_forfeit_makes_the_round_up_and_no_match_report() {
    let mut game = game_with_an_unfollowed_match_today();
    game.active_competition_ids.push("league2".to_string());

    let game = day_with_nobody_at(&["team3"], game);

    assert!(has_article(&game, ROUNDUP) && has_article(&game, STANDINGS));
    assert!(!has_article(&game, REPORT));
}
