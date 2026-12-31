//! Which competitions a season's end settles and renews.

use std::collections::HashSet;

use super::is_regenerated_at_rollover;
use crate::game::Game;

/// The competitions a rollover now settles and renews. Every step of the rollover asks this one
/// question, so a competition it leaves running keeps its table, its awards race and its figures.
pub(super) fn closing_at_rollover(game: &Game) -> HashSet<String> {
    game.competitions_in_play()
        .iter()
        .filter(|competition| is_regenerated_at_rollover(competition))
        .map(|competition| competition.id.clone())
        .collect()
}
