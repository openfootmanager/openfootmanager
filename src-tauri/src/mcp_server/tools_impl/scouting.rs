//! MCP tool implementations: scouting

use mcp_results::scouting::{
    ScoutDispatched, ScoutReport, ScoutReports, ScoutingAssignment, YouthScoutingCancelled,
    YouthScoutingReassigned, YouthScoutingStarted,
};

use crate::mcp_server::context::McpContext;
use crate::mcp_server::tools_impl::helpers::require_game;
use ofm_core::state::Career;
use std::sync::Arc;

// ─── scout_send ─────────────────────────────────────────────────────────────

pub fn scout_send<R: tauri::Runtime>(
    ctx: Arc<McpContext<R>>,
    scout_id: String,
    player_id: String,
) -> Result<ScoutDispatched, String> {
    let game = crate::commands::transfers::send_scout_internal(
        &ctx.state_manager,
        Career::Active,
        &scout_id,
        &player_id,
    )?;
    let scout_name = game
        .staff
        .iter()
        .find(|s| s.id == scout_id)
        .map(|s| format!("{} {}", s.first_name, s.last_name))
        .unwrap_or_default();
    let player_name = game
        .players
        .iter()
        .find(|p| p.id == player_id)
        .map(|p| p.match_name.clone())
        .unwrap_or_default();

    {
        use tauri::Emitter;
        let _ = ctx.app_handle.emit("game-state-changed", ());
    }

    Ok(ScoutDispatched {
        scout_id,
        scout_name,
        player_id,
        player_name,
    })
}

// ─── scout_get_reports ─────────────────────────────────────────────────────

// ─── scout_get_reports ─────────────────────────────────────────────────────

pub fn scout_get_reports(ctx: Arc<McpContext>) -> Result<ScoutReports, String> {
    let game = require_game(&ctx.state_manager)?;

    let reports = game
        .messages
        .iter()
        .filter(|m| matches!(m.category, domain::message::MessageCategory::ScoutReport))
        .filter_map(|m| {
            m.context.scout_report.as_ref().map(|r| ScoutReport {
                message_id: m.id.clone(),
                player_name: r.player_name.clone(),
                position: r.position.clone(),
                avg_rating: r.avg_rating,
                team: r.team_name.clone(),
                read: m.read,
            })
        })
        .collect();

    let active_assignments = game
        .scouting_assignments
        .iter()
        .map(|a| ScoutingAssignment {
            id: a.id.clone(),
            scout_name: game
                .staff
                .iter()
                .find(|s| s.id == a.scout_id)
                .map(|s| format!("{} {}", s.first_name, s.last_name))
                .unwrap_or_default(),
            player_name: game
                .players
                .iter()
                .find(|p| p.id == a.player_id)
                .map(|p| p.match_name.clone())
                .unwrap_or_default(),
            days_remaining: a.days_remaining,
        })
        .collect();

    Ok(ScoutReports {
        reports,
        active_assignments,
    })
}

// ─── scout_youth_start ──────────────────────────────────────────────────────

// ─── scout_youth_start ──────────────────────────────────────────────────────

pub fn scout_youth_start<R: tauri::Runtime>(
    ctx: Arc<McpContext<R>>,
    scout_id: String,
    region: Option<String>,
    objective: Option<String>,
    target_position: Option<String>,
) -> Result<YouthScoutingStarted, String> {
    crate::commands::transfers::start_youth_scouting_internal(
        &ctx.state_manager,
        Career::Active,
        &scout_id,
        region.as_deref(),
        objective.as_deref(),
        target_position.as_deref(),
        |_| (),
    )?;

    {
        use tauri::Emitter;
        let _ = ctx.app_handle.emit("game-state-changed", ());
    }

    Ok(YouthScoutingStarted { scout_id })
}

// ─── scout_youth_cancel ─────────────────────────────────────────────────────

// ─── scout_youth_cancel ─────────────────────────────────────────────────────

pub fn scout_youth_cancel<R: tauri::Runtime>(
    ctx: Arc<McpContext<R>>,
    assignment_id: String,
) -> Result<YouthScoutingCancelled, String> {
    crate::commands::transfers::cancel_youth_scouting_internal(
        &ctx.state_manager,
        Career::Active,
        &assignment_id,
        |_| (),
    )?;

    {
        use tauri::Emitter;
        let _ = ctx.app_handle.emit("game-state-changed", ());
    }

    Ok(YouthScoutingCancelled { assignment_id })
}

// ─── scout_youth_reassign ───────────────────────────────────────────────────

// ─── scout_youth_reassign ───────────────────────────────────────────────────

pub fn scout_youth_reassign<R: tauri::Runtime>(
    ctx: Arc<McpContext<R>>,
    assignment_id: String,
    scout_id: String,
) -> Result<YouthScoutingReassigned, String> {
    crate::commands::transfers::reassign_youth_scouting_internal(
        &ctx.state_manager,
        Career::Active,
        &assignment_id,
        &scout_id,
        |_| (),
    )?;

    {
        use tauri::Emitter;
        let _ = ctx.app_handle.emit("game-state-changed", ());
    }

    Ok(YouthScoutingReassigned {
        assignment_id,
        scout_id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::game::testkit::make_bootstrap_test_game;
    use crate::mcp_server::tools_impl::testkit::McpTestApp;
    use domain::staff::{Staff, StaffAttributes, StaffRole};
    use ofm_core::game::{Game, YouthScoutingAssignment, YouthScoutingObjective};
    use ofm_core::state::StateManager;

    fn scout(id: &str, last_name: &str) -> Staff {
        let mut scout = Staff::new(
            id.to_string(),
            "Sam".to_string(),
            last_name.to_string(),
            "1980-01-01".to_string(),
            StaffRole::Scout,
            StaffAttributes {
                coaching: 40,
                judging_ability: 70,
                judging_potential: 64,
                physiotherapy: 20,
            },
        );
        scout.team_id = Some("team1".to_string());
        scout
    }

    /// The manager of team1, with two scouts and one youth search run by the first.
    fn game_with_scouts() -> Game {
        let mut game = make_bootstrap_test_game();
        game.manager.hire("team1".to_string());
        game.staff.push(scout("scout-a", "Archer"));
        game.staff.push(scout("scout-b", "Baker"));
        game.youth_scouting_assignments
            .push(YouthScoutingAssignment {
                id: "search-1".to_string(),
                scout_id: "scout-a".to_string(),
                region: ofm_core::game::YouthScoutingRegion::Domestic,
                objective: YouthScoutingObjective::Balanced,
                target_position: None,
                days_remaining: 9,
            });
        game
    }

    /// Given a scout of the agent's club with nothing to do, and a player of another
    /// When the agent sends the scout to watch him
    /// Then the reply names both, one assignment is running and the screens are told once.
    #[test]
    fn sending_a_scout_starts_the_assignment_and_names_both() {
        let app = McpTestApp::with_game(game_with_scouts());

        let sent = scout_send(
            Arc::clone(&app.ctx),
            "scout-b".to_string(),
            "team2-player-3".to_string(),
        );

        assert_eq!(
            sent,
            Ok(ScoutDispatched {
                scout_id: "scout-b".to_string(),
                scout_name: "Sam Baker".to_string(),
                player_id: "team2-player-3".to_string(),
                player_name: "team2 P3".to_string(),
            })
        );
        let running: Vec<(String, String)> = app
            .game()
            .scouting_assignments
            .into_iter()
            .map(|a| (a.scout_id, a.player_id))
            .collect();
        assert_eq!(
            running,
            [("scout-b".to_string(), "team2-player-3".to_string())]
        );
        assert_eq!(app.changes_announced(), 1);
    }

    /// Given a player who does not exist
    /// When the agent sends a scout to watch him
    /// Then it is refused with the player's key, no assignment starts and the screens are not told.
    #[test]
    fn sending_a_scout_to_nobody_is_refused() {
        let app = McpTestApp::with_game(game_with_scouts());

        let refused = scout_send(
            Arc::clone(&app.ctx),
            "scout-a".to_string(),
            "nobody".to_string(),
        );

        assert_eq!(refused.err().as_deref(), Some("be.error.playerNotFound"));
        assert!(app.game().scouting_assignments.is_empty());
        assert_eq!(app.changes_announced(), 0);
    }

    /// Given a running youth search
    /// When the agent cancels it
    /// Then the reply names it, it is gone and the screens are told once.
    #[test]
    fn cancelling_a_youth_search_ends_it() {
        let app = McpTestApp::with_game(game_with_scouts());

        let cancelled = scout_youth_cancel(Arc::clone(&app.ctx), "search-1".to_string());

        assert_eq!(
            cancelled,
            Ok(YouthScoutingCancelled {
                assignment_id: "search-1".to_string()
            })
        );
        assert!(app.game().youth_scouting_assignments.is_empty());
        assert_eq!(app.changes_announced(), 1);
    }

    fn start_search(
        app: &McpTestApp,
        region: Option<&str>,
        objective: Option<&str>,
        target_position: Option<&str>,
    ) -> Result<YouthScoutingStarted, String> {
        scout_youth_start(
            Arc::clone(&app.ctx),
            "scout-b".to_string(),
            region.map(str::to_string),
            objective.map(str::to_string),
            target_position.map(str::to_string),
        )
    }

    /// Given an idle scout
    /// When the agent starts an international search for a goalkeeper with high potential
    /// Then the reply names the scout, that search is running and the screens are told once.
    #[test]
    fn starting_a_youth_search_runs_the_one_asked_for() {
        let app = McpTestApp::with_game(game_with_scouts());

        let started = start_search(
            &app,
            Some("International"),
            Some("HighPotential"),
            Some("GK"),
        );

        assert_eq!(
            started,
            Ok(YouthScoutingStarted {
                scout_id: "scout-b".to_string()
            })
        );
        let game = app.game();
        let search = game.youth_scouting_assignments.last().expect("the search");
        assert_eq!(search.scout_id, "scout-b");
        assert_eq!(
            (search.region, search.objective),
            (
                ofm_core::game::YouthScoutingRegion::International,
                YouthScoutingObjective::HighPotential
            )
        );
        assert_eq!(
            search.target_position,
            Some(domain::player::Position::Goalkeeper)
        );
        assert_eq!(app.changes_announced(), 1);
    }

    /// Given an idle scout
    /// When the agent sends the options empty, as the screen does for its defaults
    /// Then the search is for any position, not refused.
    #[test]
    fn empty_youth_search_options_mean_the_screens_defaults() {
        let mut game = game_with_scouts();
        game.youth_scouting_assignments.clear();
        let app = McpTestApp::with_game(game);

        start_search(&app, Some(""), Some(""), Some("")).expect("the default search");

        let game = app.game();
        let search = &game.youth_scouting_assignments[0];
        assert_eq!(
            (search.region, search.objective),
            (
                ofm_core::game::YouthScoutingRegion::Domestic,
                YouthScoutingObjective::Balanced
            )
        );
        assert_eq!(search.target_position, None);
    }

    /// Given an idle scout
    /// When the agent names a region, an objective or a position that does not exist
    /// Then each is refused with the screen's own reason, no search starts and the screens are not
    ///      told.
    #[test]
    fn an_unknown_youth_search_option_is_refused_with_the_screens_reason() {
        let app = McpTestApp::with_game(game_with_scouts());

        let refusals = [
            start_search(&app, Some("Atlantis"), None, None),
            start_search(&app, None, Some("Wonderkid"), None),
            start_search(&app, None, None, Some("Sweeper")),
        ]
        .map(|refused| refused.expect_err("no such option"));

        assert_eq!(
            refusals,
            [
                "be.error.transfers.invalidYouthScoutingRegion",
                "be.error.transfers.invalidYouthScoutingObjective",
                "be.error.transfers.invalidYouthScoutingTargetPosition",
            ]
        );
        assert_eq!(app.game().youth_scouting_assignments.len(), 1);
        assert_eq!(app.changes_announced(), 0);
    }

    /// Given a running youth search
    /// When the agent cancels one that does not exist
    /// Then it is refused, the running one goes on and the screens are not told.
    #[test]
    fn cancelling_an_unknown_youth_search_is_refused() {
        let app = McpTestApp::with_game(game_with_scouts());

        let refused = scout_youth_cancel(Arc::clone(&app.ctx), "search-9".to_string());

        assert_eq!(
            refused.err().as_deref(),
            Some("be.error.scouting.youthAssignmentNotFound")
        );
        assert_eq!(app.game().youth_scouting_assignments.len(), 1);
        assert_eq!(app.changes_announced(), 0);
    }

    /// Given a youth search run by one scout
    /// When the agent hands it to another
    /// Then the reply names both ids, the other scout runs it and the screens are told once.
    #[test]
    fn reassigning_a_youth_search_changes_its_scout() {
        let app = McpTestApp::with_game(game_with_scouts());

        let reassigned = scout_youth_reassign(
            Arc::clone(&app.ctx),
            "search-1".to_string(),
            "scout-b".to_string(),
        );

        assert_eq!(
            reassigned,
            Ok(YouthScoutingReassigned {
                assignment_id: "search-1".to_string(),
                scout_id: "scout-b".to_string(),
            })
        );
        assert_eq!(app.game().youth_scouting_assignments[0].scout_id, "scout-b");
        assert_eq!(app.changes_announced(), 1);
    }

    /// Given a youth search run by one scout
    /// When the agent hands it to the same scout
    /// Then it is refused, nothing changes and the screens are not told.
    #[test]
    fn reassigning_a_youth_search_to_its_own_scout_is_refused() {
        let app = McpTestApp::with_game(game_with_scouts());

        let refused = scout_youth_reassign(
            Arc::clone(&app.ctx),
            "search-1".to_string(),
            "scout-a".to_string(),
        );

        assert_eq!(
            refused.err().as_deref(),
            Some("be.error.scouting.scoutAlreadyAssignedToSearch")
        );
        assert_eq!(app.game().youth_scouting_assignments[0].scout_id, "scout-a");
        assert_eq!(app.changes_announced(), 0);
    }

    /// Given no active game
    /// When an agent uses any of the three scouting writes
    /// Then each says there is no session.
    #[test]
    fn the_scouting_writes_need_an_active_game() {
        let app = McpTestApp::new(StateManager::new());
        let none = "be.error.noActiveGameSession".to_string();
        let id = || "x".to_string();

        assert_eq!(
            scout_send(Arc::clone(&app.ctx), id(), id()).err(),
            Some(none.clone())
        );
        assert_eq!(
            scout_youth_cancel(Arc::clone(&app.ctx), id()).err(),
            Some(none.clone())
        );
        assert_eq!(
            scout_youth_reassign(Arc::clone(&app.ctx), id(), id()).err(),
            Some(none)
        );
    }
}
