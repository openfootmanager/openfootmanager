//! A game as JSON, for the tests that hold a refused write to "the game is exactly as it was".
//!
//! `StateManager::update_game` raises `Game::revision` before it runs the closure, so a write that
//! is then refused (a stale career, a failed check) still moves that one number: it orders the
//! snapshots a screen receives, and it is not part of what the game holds. Comparing two
//! snapshots with it left in would call every refusal a change, so the comparison takes it out
//! and holds every other field to equality.

use ofm_core::game::Game;
use ofm_core::state::StateManager;
use serde_json::Value;

/// `game` as JSON without its `revision`. It is the truthful form (`ofm_core::wire::truthful_value`):
/// the game's own serializer is a reader's copy that writes every potential as 0, so a refused write
/// that changed only a potential would compare equal.
pub(crate) fn game_json(game: &Game) -> Value {
    let mut value = ofm_core::wire::truthful_value(game).expect("a game serialises");
    if let Some(fields) = value.as_object_mut() {
        fields.remove("revision");
    }
    value
}

/// The active game as JSON without its `revision`.
pub(crate) fn active_game_json(state: &StateManager) -> Value {
    state.get_game(game_json).expect("an active game")
}

#[cfg(test)]
mod tests {
    use super::{active_game_json, game_json};
    use chrono::{TimeZone, Utc};
    use domain::manager::Manager;
    use ofm_core::clock::GameClock;
    use ofm_core::game::Game;
    use ofm_core::state::StateManager;

    fn game() -> Game {
        let clock = GameClock::new(Utc.with_ymd_and_hms(2031, 7, 1, 12, 0, 0).unwrap());
        let manager = Manager::new(
            "m".into(),
            "A".into(),
            "B".into(),
            "1980-01-01".into(),
            "England".into(),
        );
        Game::new(clock, manager, vec![], vec![], vec![], vec![])
    }

    /// Given a game and the same game after a write that raised only its revision
    /// When both are taken as JSON
    /// Then they are equal, and a game that differs in anything else is not.
    #[test]
    fn a_snapshot_ignores_the_revision_and_nothing_else() {
        let base = game();
        let mut bumped = base.clone();
        bumped.revision += 7;
        let mut changed = base.clone();
        changed.career_token += 1;

        assert_eq!(game_json(&base), game_json(&bumped));
        assert_ne!(game_json(&base), game_json(&changed));
    }

    fn a_game_with_a_player_of_potential(potential: u8) -> Game {
        let attributes = serde_json::from_value(serde_json::json!({
            "pace": 50, "stamina": 50, "strength": 50, "agility": 50, "passing": 50,
            "shooting": 50, "tackling": 50, "dribbling": 50, "defending": 50,
            "positioning": 50, "vision": 50, "decisions": 50, "composure": 50,
            "aggression": 50, "teamwork": 50, "leadership": 50,
            "handling": 50, "reflexes": 50, "aerial": 50
        }))
        .expect("attributes");
        let mut player = domain::player::Player::new(
            "p1".to_string(),
            "P".to_string(),
            "P".to_string(),
            "2000-01-01".to_string(),
            "GB".to_string(),
            domain::player::Position::Midfielder,
            attributes,
        );
        player.potential = potential;
        let mut game = game();
        game.players.push(player);
        game
    }

    /// Given two games that differ only in one player's potential (70 and 71)
    /// When both are taken as JSON
    /// Then they differ: the snapshot reads the truth, so a refused write that changed a potential
    ///      is seen.
    #[test]
    fn a_snapshot_sees_a_change_of_potential() {
        let before = a_game_with_a_player_of_potential(70);
        let after = a_game_with_a_player_of_potential(71);

        assert_ne!(game_json(&before), game_json(&after));
    }

    /// Given an installed game that a refused write has raised the revision of
    /// When the active game is taken as JSON before and after
    /// Then the two are equal.
    #[test]
    fn the_active_game_snapshot_survives_a_write_that_changes_nothing() {
        let state = StateManager::new();
        state.set_game(game());
        let before = active_game_json(&state);

        state.update_game(|_| ());

        assert_eq!(active_game_json(&state), before);
    }
}
