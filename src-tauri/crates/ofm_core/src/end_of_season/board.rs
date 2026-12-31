use super::season_report::SeasonReport;
use crate::game::Game;
use std::collections::HashSet;

// Other managers get their credit later, from the archived editions.
pub(super) fn review_user_manager(game: &mut Game, report: &SeasonReport) {
    let user_team_id = report.user_team_id.as_str();
    if let Some(standing) = &report.user_standing {
        let team_name = game
            .teams
            .iter()
            .find(|t| t.id == user_team_id)
            .map(|t| t.name.clone())
            .unwrap_or_default();
        let today = game.clock.current_date.format("%Y-%m-%d").to_string();
        let board_stint =
            crate::board_state::open_stint_id(&game.board, &game.manager.id, user_team_id);
        crate::manager_records::credit_league_season(
            &mut game.manager,
            &crate::manager_records::LeagueSeason {
                team_id: user_team_id,
                team_name: &team_name,
                won: standing.won,
                drawn: standing.drawn,
                lost: standing.lost,
                position: report.summary.user_position,
                on: &today,
                board_stint,
            },
        );
    }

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
