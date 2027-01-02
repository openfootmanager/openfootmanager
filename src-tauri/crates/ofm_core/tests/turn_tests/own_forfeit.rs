//! The match of the player's own club when a side cannot field seven (#806): it is forfeited like
//! any other, and the player is told once.

use domain::league::{FixtureStatus, UnplayedReason};
use domain::message::InboxMessage;
use ofm_core::game::Game;
use ofm_core::{matchday, turn};

use super::user_matchday::game_before_the_users_match;

/// The player's club, "team1", is at home to "team2" today, and `without_players` have nobody left;
/// there is no free agent to sign.
fn match_day_with_nobody_at(without_players: &[&str]) -> Game {
    let mut game = game_before_the_users_match();
    game.players.retain(|player| {
        player
            .team_id
            .as_deref()
            .is_none_or(|club| !without_players.contains(&club))
    });
    game
}

fn forfeit_messages(game: &Game) -> Vec<&InboxMessage> {
    game.messages
        .iter()
        .filter(|message| message.id.starts_with("forfeit_"))
        .collect()
}

/// Everything the player is left with after a forfeit of their match `fix1`: the score, the reason,
/// no report, and one message, by its key, that carries the score.
fn assert_own_match_forfeited(game: &Game, score: (u8, u8), subject_key: &str) {
    let fixture = &game.competitions[0].fixtures[0];
    assert_eq!(fixture.status, FixtureStatus::Completed);
    let result = fixture.result.as_ref().expect("the match has a result");
    assert_eq!((result.home_goals, result.away_goals), score);
    assert_eq!(result.unplayed, Some(UnplayedReason::NoSideToField));
    assert!(result.report.is_none());

    let messages = forfeit_messages(game);
    assert_eq!(messages.len(), 1, "one message about the match");
    assert!(
        ofm_core::inbox::already_emitted(game, "forfeit_fix1"),
        "the message is written down as sent, so it is not sent again"
    );
    assert_eq!(messages[0].subject_key.as_deref(), Some(subject_key));
    let card = messages[0]
        .context
        .match_result
        .as_ref()
        .expect("the message carries the match");
    assert_eq!((card.home_goals, card.away_goals), score);
    assert!(
        !game
            .messages
            .iter()
            .any(|message| message.id == "result_fix1"),
        "no second message speaks of a match that was played"
    );
}

/// Given the player's match today, and nobody left at their club
/// When the day is processed
/// Then the match is lost 3-0, and one message says the club could not field anyone
#[test]
fn the_players_club_forfeits_when_it_has_nobody() {
    let mut game = match_day_with_nobody_at(&["team1"]);

    turn::process_day(&mut game);

    assert_own_match_forfeited(&game, (0, 3), "be.msg.matchForfeited.subject.us");
}

/// Given the player's match today, and nobody left at the opponent
/// When the day is processed
/// Then the match is won 3-0, and one message says the opponent could not field anyone
#[test]
fn the_players_club_is_awarded_the_match_when_the_opponent_has_nobody() {
    let mut game = match_day_with_nobody_at(&["team2"]);

    turn::process_day(&mut game);

    assert_own_match_forfeited(&game, (3, 0), "be.msg.matchForfeited.subject.opponent");
}

/// Given the player's match today, and six players left at the opponent
/// When the day is processed
/// Then the match is won 3-0 as a forfeit: it is not left standing because six can be picked
#[test]
fn the_players_club_is_awarded_the_match_when_the_opponent_has_six() {
    let mut game = game_before_the_users_match();
    let mut kept = 0;
    game.players.retain(|player| {
        if player.team_id.as_deref() != Some("team2") {
            return true;
        }
        kept += 1;
        kept <= 6
    });

    turn::process_day(&mut game);

    assert_own_match_forfeited(&game, (3, 0), "be.msg.matchForfeited.subject.opponent");
}

/// Given the player's match today, and nobody left at either club
/// When the day is processed
/// Then it is a goalless draw, and one message says that neither side could play
#[test]
fn a_match_of_the_players_club_neither_side_can_play_is_told_as_such() {
    let mut game = match_day_with_nobody_at(&["team1", "team2"]);

    turn::process_day(&mut game);

    assert_own_match_forfeited(&game, (0, 0), "be.msg.matchForfeited.subject.neither");
}

/// The game after the player's match day, delegated in one call, as the screen's delegate choice, an
/// agent and the season harness play it.
fn delegated(mut game: Game) -> (Game, matchday::UserMatchdayOutcome) {
    let outcome = matchday::play_user_matchday_with_capture(&mut game, Some(0), 0, &mut |_| {})
        .expect("the day goes on");
    (game, outcome)
}

/// Delegates the match with nobody left at the `short` clubs: it is forfeited with that score and
/// message, and the next day comes.
fn assert_forfeited_when_delegated(short: &[&str], score: (u8, u8), subject_key: &str) {
    let before = match_day_with_nobody_at(short);
    let tomorrow = before.clock.now().add_days(1);

    let (game, outcome) = delegated(before);

    assert!(outcome.report.is_none(), "nothing was played");
    assert_own_match_forfeited(&game, score, subject_key);
    assert_eq!(game.clock.now(), tomorrow);
}

/// Given the player's match today, and nobody left at their club
/// When the match is delegated
/// Then it is lost 3-0 with the message about their club, and the next day comes
#[test]
fn a_delegated_match_is_forfeited_when_the_players_club_has_nobody() {
    assert_forfeited_when_delegated(&["team1"], (0, 3), "be.msg.matchForfeited.subject.us");
}

/// Given the player's match today, and nobody left at the opponent
/// When the match is delegated
/// Then it is won 3-0 with the message about the opponent, and the next day comes
#[test]
fn a_delegated_match_is_forfeited_when_the_opponent_has_nobody() {
    assert_forfeited_when_delegated(&["team2"], (3, 0), "be.msg.matchForfeited.subject.opponent");
}

/// Given the player's match today, and nobody left at either club
/// When the match is delegated
/// Then it is a goalless draw with the message about both, and the next day comes
#[test]
fn a_delegated_match_neither_side_can_play_is_forfeited() {
    assert_forfeited_when_delegated(
        &["team1", "team2"],
        (0, 0),
        "be.msg.matchForfeited.subject.neither",
    );
}

/// Given the player's match today that a side has nobody for, and other matches the same day
/// When the match is delegated
/// Then the rest of the round and of the world is played, and the digest has the table from before
///      the round to compare with
#[test]
fn the_rest_of_the_day_is_played_around_a_forfeited_match() {
    let (game, outcome) = delegated(match_day_with_nobody_at(&["team2"]));

    let unplayed: Vec<&str> = game
        .competitions
        .iter()
        .flat_map(|competition| &competition.fixtures)
        .filter(|fixture| {
            fixture.id != "fix1"
                && fixture
                    .result
                    .as_ref()
                    .is_none_or(|result| result.report.is_none())
        })
        .map(|fixture| fixture.id.as_str())
        .collect();
    assert!(unplayed.is_empty(), "not played: {unplayed:?}");
    let context = outcome.league_round_context.expect("the league's round");
    assert!(context.previous_standings.iter().all(|row| row.played == 0));
    assert_eq!(
        game.league.as_ref().map(|league| league.id.as_str()),
        Some("league1"),
        "the player still looks at their own league"
    );
}

/// What a forfeit of the player's match leaves behind that has to be the same however the day was
/// played: the result and the two clubs' rows, the mail about the match, the board's and the fans'
/// view of the manager, and the date.
fn aftermath(game: &Game) -> serde_json::Value {
    let league = &game.competitions[0];
    let rows: Vec<_> = league
        .standings
        .iter()
        .filter(|row| ["team1", "team2"].contains(&row.team_id.as_str()))
        .collect();
    let mail: Vec<_> = forfeit_messages(game)
        .iter()
        .map(|message| (&message.id, &message.date))
        .collect();
    serde_json::json!({
        "fixture": league.fixtures[0],
        "rows": rows,
        "mail": mail,
        "board": game.manager.satisfaction,
        "fans": game.manager.fan_approval,
        "date": game.clock.current_date,
    })
}

/// The day's sweep and delegating the match leave the same behind when the `short` club has nobody.
fn assert_same_aftermath_either_way(short: &str) {
    let mut swept = match_day_with_nobody_at(&[short]);
    let (played, _) = delegated(swept.clone());

    turn::process_day(&mut swept);

    assert_eq!(aftermath(&swept), aftermath(&played));
}

/// Given one match day of the player's on which their club has nobody
/// When it is played by the day's sweep, and by delegating the match
/// Then both leave the same behind
#[test]
fn a_forfeit_by_the_players_club_is_the_same_whichever_way_the_day_is_played() {
    assert_same_aftermath_either_way("team1");
}

/// Given one match day of the player's on which the opponent has nobody
/// When it is played by the day's sweep, and by delegating the match
/// Then both leave the same behind
#[test]
fn a_forfeit_by_the_opponent_is_the_same_whichever_way_the_day_is_played() {
    assert_same_aftermath_either_way("team2");
}

/// The board and the fans think the same of the manager after a match day on which the `short` club
/// has nobody as after the same day with that match put off a week.
fn assert_nobody_answers_the_forfeit(short: &str) {
    let day = match_day_with_nobody_at(&[short]);
    let mut without_the_match = day.clone();
    without_the_match.competitions[0].fixtures[0].date = "2025-06-22".to_string();
    without_the_match.league = Some(without_the_match.competitions[0].clone());

    let (played, _) = delegated(day);
    turn::process_day(&mut without_the_match);

    let standing = |game: &Game| (game.manager.satisfaction, game.manager.fan_approval);
    assert_eq!(standing(&played), standing(&without_the_match));
}

/// Given the player's match day on which their club has nobody
/// When it is played
/// Then the board and the fans do not answer a match nobody played
#[test]
fn neither_the_board_nor_the_fans_answer_a_forfeit_by_the_players_club() {
    assert_nobody_answers_the_forfeit("team1");
}

/// Given the player's match day on which the opponent has nobody
/// When it is played
/// Then the board and the fans do not answer a match nobody played
#[test]
fn neither_the_board_nor_the_fans_answer_a_forfeit_by_the_opponent() {
    assert_nobody_answers_the_forfeit("team2");
}

/// Given a match today between two other clubs, one of which has nobody left
/// When the day is processed
/// Then it is forfeited and the player is sent no message about it
#[test]
fn a_forfeit_of_other_clubs_sends_the_player_nothing() {
    let mut game = match_day_with_nobody_at(&["team5"]);

    turn::process_day(&mut game);

    let result = game.competitions[0].fixtures[1].result.as_ref();
    assert_eq!(
        result.and_then(|result| result.unplayed),
        Some(UnplayedReason::NoSideToField)
    );
    assert!(forfeit_messages(&game).is_empty());
}
