use super::competitions_still_in_play;
use crate::game::Game;

/// A global rollover starts a new competitive season, but foreign league editions can still
/// be in play. Their per-competition records last until those editions are actually renewed.
pub(super) fn reset_for_new_season(game: &mut Game) {
    let retained = competitions_still_in_play(game);
    for player in &mut game.players {
        // The review is owed in the new season. Only the finished season's totals go.
        let deferred = player.season_stints.retirement_deferred;
        player.reset_season_totals();
        player.season_stints.retirement_deferred = deferred;
        player
            .league_stats_by_competition
            .retain(|id, _| retained.contains(id));
    }
}
