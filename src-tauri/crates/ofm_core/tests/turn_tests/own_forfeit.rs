//! The match of the player's own club when a side has nobody to field (#806): it is forfeited like
//! any other, and the player is told once.

use domain::league::{FixtureStatus, UnplayedReason};
use domain::message::InboxMessage;
use ofm_core::game::Game;
use ofm_core::turn;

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

/// Given the player's match today, and nobody left at either club
/// When the day is processed
/// Then it is a goalless draw, and one message says that neither side could play
#[test]
fn a_match_of_the_players_club_neither_side_can_play_is_told_as_such() {
    let mut game = match_day_with_nobody_at(&["team1", "team2"]);

    turn::process_day(&mut game);

    assert_own_match_forfeited(&game, (0, 0), "be.msg.matchForfeited.subject.neither");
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
