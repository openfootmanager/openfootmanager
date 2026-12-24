use chrono::{Months, NaiveDate};
use domain::league::League;
use domain::world_history::{DepartedContender, HistoricalSeasonAwardsRecord};
use std::collections::HashSet;

use super::is_regenerated_at_rollover;
use crate::game::Game;
use crate::season_awards::compute_division_season_awards;

/// Keeps the award winners of every league whose season the rollover ends, each under its own
/// season. Called before players age, retire and have their league stats cleared, which the awards
/// are read from. A league still being played keeps its stats and is recorded at the rollover that
/// ends it.
///
/// A league with a match settled by scoreline has no player awards that season: nobody was credited
/// with that match, so its stats leave part of the season out. Its manager award rests on the
/// table, which has every result.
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
            let record = compute_division_season_awards(game, league)
                .winners(league.season, Some(league.id.clone()));
            if has_a_scoreline_result(league) {
                manager_award_only(record)
            } else {
                record
            }
        })
        .collect();
    for record in records {
        game.world_history.record_season_awards(record);
    }
    forget_departed_contenders(game);
}

/// Whether a match of `league` was settled without being played: only the match engine leaves a
/// report.
fn has_a_scoreline_result(league: &League) -> bool {
    league
        .fixtures
        .iter()
        .filter(|fixture| fixture.counts_for_league_standings())
        .filter_map(|fixture| fixture.result.as_ref())
        .any(|result| result.report.is_none())
}

fn manager_award_only(record: HistoricalSeasonAwardsRecord) -> HistoricalSeasonAwardsRecord {
    HistoricalSeasonAwardsRecord {
        season: record.season,
        competition_id: record.competition_id,
        manager_of_season: record.manager_of_season,
        golden_boot: None,
        assist_king: None,
        player_of_year: None,
        clean_sheet_king: None,
        most_appearances: None,
        young_player: None,
    }
}

/// Drops those who left while a league was being played once it has no more use for them: it has
/// just been recorded, has gone on to another season, or a year has passed and it never finished.
fn forget_departed_contenders(game: &mut Game) {
    let still_in_play: HashSet<(String, u32)> = game
        .competitions_in_play()
        .iter()
        .filter(|competition| !is_regenerated_at_rollover(competition))
        .map(|competition| (competition.id.clone(), competition.season))
        .collect();
    let today = game.clock.current_date.date_naive();
    let left_within_a_year = |contender: &DepartedContender| {
        NaiveDate::parse_from_str(&contender.left_on, "%Y-%m-%d")
            .ok()
            .and_then(|left_on| left_on.checked_add_months(Months::new(12)))
            .is_some_and(|expiry| today < expiry)
    };
    game.world_history.departed_contenders.retain(|contender| {
        still_in_play.contains(&(contender.competition_id.clone(), contender.season))
            && left_within_a_year(contender)
    });
}
