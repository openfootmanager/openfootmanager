use crate::game::Game;
use std::collections::HashSet;

/// A global rollover starts a new competitive season, but foreign league editions can still
/// be in play. Their per-competition records last until those editions are actually renewed.
pub(super) fn reset_for_new_season(game: &mut Game, closing: &HashSet<String>) {
    let retained = super::competitions::left_running(game, closing);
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

/// Clears what the players did in the `closing` leagues, whose awards have been recorded. Their
/// season totals run on to the next rollover.
pub(super) fn clear_league_figures(game: &mut Game, closing: &HashSet<String>) {
    for player in &mut game.players {
        player
            .league_stats_by_competition
            .retain(|id, _| !closing.contains(id));
    }
}
