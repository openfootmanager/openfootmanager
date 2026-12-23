use super::{competitions_still_in_play, is_regenerated_at_rollover};
use crate::game::Game;
use crate::season_awards::compute_division_season_awards;

/// Keeps the award winners of every league whose season the rollover ends, each under its own
/// season. Called before players age, retire and have their league stats cleared, which the awards
/// are read from. A league still being played keeps its stats and is recorded at the rollover that
/// ends it.
///
/// Both halves of a split season are leagues here, each with its own awards: this is not the list
/// prize money is paid from, which counts such a division once.
pub(super) fn record_finished_leagues(game: &mut Game) {
    let records: Vec<_> = game
        .competitions_in_play()
        .iter()
        .filter(|competition| crate::world::ladder::is_ladder_table(competition))
        .filter(|league| is_regenerated_at_rollover(league))
        .map(|league| {
            compute_division_season_awards(game, league)
                .winners(league.season, Some(league.id.clone()))
        })
        .collect();
    for record in records {
        game.world_history.record_season_awards(record);
    }
    // A league just recorded has no more use for those who left while it was being played.
    let still_in_play = competitions_still_in_play(game);
    game.world_history
        .departed_contenders
        .retain(|contender| still_in_play.contains(&contender.competition_id));
}
