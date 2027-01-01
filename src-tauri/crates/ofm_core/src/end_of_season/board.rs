use super::season_report::SeasonReport;
use super::{club_league_tables, division_finished_on};
use crate::game::Game;
use domain::edition_archive::CompletedEdition;
use domain::league::{League, StandingEntry};
use std::collections::HashSet;

pub(super) fn review_user_manager(
    game: &mut Game,
    report: &SeasonReport,
    closing: &HashSet<String>,
) {
    credit_user_manager(game, report, closing);

    let user_team_id = report.user_team_id.as_str();
    let obj_delta = crate::board_objectives::evaluate_objectives(game);
    let before = game.manager.satisfaction;
    let new_sat = (before as i16 + obj_delta as i16).clamp(0, 100) as u8;
    game.manager.satisfaction = new_sat;
    // A legacy season's objectives judge the season's results, as the review does a mandate's.
    if let Some(stint_id) =
        crate::board_state::open_stint_id(&game.board, &game.manager.id, user_team_id)
    {
        crate::board_state::record_pressure(
            game,
            stint_id,
            domain::board::PressureCause::Review,
            i32::from(new_sat) - i32::from(before),
            new_sat,
        );
    }
    // The user's manager is also listed in `game.managers`, where the managers list and a live
    // match's AI profile read him; bring that copy up to the season just credited now, not at the
    // next day's sync.
    game.sync_user_manager_record();
    // The first day of the next season generates fresh objectives.
    game.board_objectives.clear();
}

// Other managers get their credit later, from the archived editions.
fn credit_user_manager(game: &mut Game, report: &SeasonReport, closing: &HashSet<String>) {
    let team_id = report.user_team_id.as_str();
    let team_name = game
        .teams
        .iter()
        .find(|team| team.id == team_id)
        .map(|team| team.name.clone())
        .unwrap_or_default();
    let today = game.clock.current_date.format("%Y-%m-%d").to_string();
    let board_stint = crate::board_state::open_stint_id(&game.board, &game.manager.id, team_id);
    for (position, standing) in
        league_results(&game.competitions, &game.edition_archive, report, closing)
    {
        crate::manager_records::credit_league_season(
            &mut game.manager,
            &crate::manager_records::LeagueSeason {
                team_id,
                team_name: &team_name,
                won: standing.won,
                drawn: standing.drawn,
                lost: standing.lost,
                position,
                on: &today,
                board_stint,
            },
        );
    }
}

/// The user's club's place and row in each of its league tables that closes now, in the order they
/// ended. A split season has two, and the report only the one the year ended on.
fn league_results(
    competitions: &[League],
    archive: &[CompletedEdition],
    report: &SeasonReport,
    closing: &HashSet<String>,
) -> Vec<(u32, StandingEntry)> {
    let club_id = report.user_team_id.as_str();
    let mut tables: Vec<&League> = club_league_tables(competitions, club_id).collect();
    if tables.is_empty() {
        // An old save can have its only league outside the list, in the `league` mirror.
        return report
            .user_standing
            .iter()
            .map(|standing| (report.summary.user_position, standing.clone()))
            .collect();
    }
    // An edition counts once, when it enters the archive, as it does for the other managers.
    tables.retain(|table| {
        closing.contains(&table.id)
            && !archive
                .iter()
                .any(|edition| edition.is_edition_of(&table.id, table.season))
    });
    tables.sort_by(|left, right| division_finished_on(left).cmp(&division_finished_on(right)));
    tables
        .into_iter()
        .filter_map(|table| {
            (1..)
                .zip(table.sorted_standings())
                .find(|(_, row)| row.team_id == club_id)
        })
        .collect()
}

// The board needs the final tables before promotion and relegation replace them.
pub(super) fn close_forecasts_and_renew_budgets(
    game: &mut Game,
    season: u32,
    finishing_clubs: &HashSet<String>,
) {
    crate::board_expectations::close_completed_editions(game);
    crate::board_state::prune_stints(game, season);
    crate::finances::open_new_season_envelopes(game, finishing_clubs);
}
