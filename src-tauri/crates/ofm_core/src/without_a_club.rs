//! How long a free agent has been without a club.
//!
//! A release is in his own history. A player who never had a club, one a package leaves unattached or
//! one made to fill a national squad, has no such entry, so the day he is first seen is noted.

use crate::game::Game;

/// Notes today as the first day without a club of every free agent whose own history does not say
/// since when he waits. Returns whether there was one.
pub fn note_who_is_free(game: &mut Game) -> bool {
    let today = game.clock.today().to_iso();
    let mut noted = false;
    for player in &mut game.players {
        noted |= player.note_without_a_club(&today);
    }
    noted
}
