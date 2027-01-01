//! MCP tool implementations: training

use mcp_results::training::{
    PlayerTrainingFocusUpdated, TrainingGroupsUpdated, TrainingScheduleUpdated, TrainingSettings,
    TrainingUpdated,
};

use crate::mcp_server::context::McpContext;
use crate::mcp_server::tools_impl::helpers::{require_game, serde_label, user_team};
use ofm_core::state::Career;
use std::sync::Arc;

// ─── training_get ───────────────────────────────────────────────────────────

pub fn training_get(ctx: Arc<McpContext>) -> Result<TrainingSettings, String> {
    let game = require_game(&ctx.state_manager)?;
    let team = user_team(&game)?;

    let team_id = team.id.as_str();

    // Count players by condition level
    let players: Vec<_> = game
        .players
        .iter()
        .filter(|p| p.team_id.as_deref() == Some(team_id))
        .collect();

    let avg_condition = if players.is_empty() {
        0u32
    } else {
        players.iter().map(|p| p.condition as u32).sum::<u32>() / players.len() as u32
    };
    let avg_fitness = if players.is_empty() {
        0u32
    } else {
        players.iter().map(|p| p.fitness as u32).sum::<u32>() / players.len() as u32
    };
    let injured_count = players.iter().filter(|p| p.injury.is_some()).count();

    Ok(TrainingSettings {
        team_name: team.name.clone(),
        focus: serde_label(&team.training_focus),
        intensity: serde_label(&team.training_intensity),
        schedule: serde_label(&team.training_schedule),
        group_count: team.training_groups.len(),
        avg_condition,
        avg_fitness,
        injured_players: injured_count,
    })
}

// ─── training_set_focus_intensity ──────────────────────────────────────────

pub fn training_set_focus_intensity<R: tauri::Runtime>(
    ctx: Arc<McpContext<R>>,
    focus: String,
    intensity: String,
) -> Result<TrainingUpdated, String> {
    let game = crate::commands::squad::set_training_internal(
        &ctx.state_manager,
        Career::Active,
        &focus,
        &intensity,
    )?;
    let team = user_team(&game)?;

    {
        use tauri::Emitter;
        let _ = ctx.app_handle.emit("game-state-changed", ());
    }

    Ok(TrainingUpdated {
        focus: serde_label(&team.training_focus),
        intensity: serde_label(&team.training_intensity),
    })
}

// ─── training_set_schedule ─────────────────────────────────────────────────

pub fn training_set_schedule<R: tauri::Runtime>(
    ctx: Arc<McpContext<R>>,
    schedule: String,
) -> Result<TrainingScheduleUpdated, String> {
    let game = crate::commands::squad::set_training_schedule_internal(
        &ctx.state_manager,
        Career::Active,
        &schedule,
    )?;
    let team = user_team(&game)?;

    {
        use tauri::Emitter;
        let _ = ctx.app_handle.emit("game-state-changed", ());
    }

    Ok(TrainingScheduleUpdated {
        schedule: serde_label(&team.training_schedule),
    })
}

// ─── training_set_groups ────────────────────────────────────────────────────

// ─── training_set_groups ────────────────────────────────────────────────────

pub fn training_set_groups<R: tauri::Runtime>(
    ctx: Arc<McpContext<R>>,
    groups_json: String,
) -> Result<TrainingGroupsUpdated, String> {
    let groups: Vec<domain::team::TrainingGroup> = serde_json::from_str(&groups_json)
        .map_err(|e| format!("Invalid training groups JSON: {}", e))?;

    let group_count = groups.len();
    crate::commands::squad::set_training_groups_internal(
        &ctx.state_manager,
        Career::Active,
        groups,
    )?;

    {
        use tauri::Emitter;
        let _ = ctx.app_handle.emit("game-state-changed", ());
    }

    Ok(TrainingGroupsUpdated { group_count })
}

// ─── training_set_player_focus ──────────────────────────────────────────────

// ─── training_set_player_focus ──────────────────────────────────────────────

pub fn training_set_player_focus<R: tauri::Runtime>(
    ctx: Arc<McpContext<R>>,
    player_id: String,
    focus: Option<&serde_json::Value>,
) -> Result<PlayerTrainingFocusUpdated, String> {
    let game = crate::commands::squad::set_player_training_focus_internal(
        &ctx.state_manager,
        Career::Active,
        &player_id,
        focus,
    )?;

    let player = game
        .players
        .iter()
        .find(|p| p.id == player_id)
        .ok_or("be.error.playerNotFound")?;

    {
        use tauri::Emitter;
        let _ = ctx.app_handle.emit("game-state-changed", ());
    }

    Ok(PlayerTrainingFocusUpdated {
        player_id,
        player_name: player.match_name.clone(),
        focus: player.training_focus.as_ref().map(serde_label),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::game::testkit::make_bootstrap_test_game;
    use crate::mcp_server::tools_impl::testkit::McpTestApp;
    use domain::team::{TrainingFocus, TrainingIntensity, TrainingSchedule};

    fn training_app() -> McpTestApp {
        let mut game = make_bootstrap_test_game();
        game.manager.hire("team2".to_string());
        McpTestApp::with_game(game)
    }

    fn individual_training_app() -> McpTestApp {
        let mut game = make_bootstrap_test_game();
        game.manager.hire("team1".into());
        game.players[0].training_focus = Some(TrainingFocus::Recovery);
        McpTestApp::with_game(game)
    }

    /// Given recovery training, when an agent sends a number, then the player keeps training and no change is announced.
    #[test]
    fn a_numeric_focus_never_clears_a_players_training() {
        let app = individual_training_app();
        let revision = app.game().revision;
        let result = training_set_player_focus(
            app.ctx.clone(),
            "team1-player-0".into(),
            Some(&serde_json::json!(0)),
        );
        assert_eq!(
            result.err().as_deref(),
            Some("be.error.unknownTrainingFocus")
        );
        assert_eq!(
            app.game().players[0].training_focus,
            Some(TrainingFocus::Recovery)
        );
        assert_eq!(app.game().revision, revision);
        assert_eq!(app.changes_announced(), 0);
    }

    /// Given recovery training, when the agent omits the focus or sends null, then the reply confirms the clear.
    #[test]
    fn a_player_returns_to_team_training_when_the_focus_is_cleared() {
        for focus in [None, Some(&serde_json::Value::Null)] {
            let app = individual_training_app();
            let reply =
                training_set_player_focus(app.ctx.clone(), "team1-player-0".into(), focus).unwrap();
            assert_eq!(app.game().players[0].training_focus, None);
            assert_eq!(reply.focus, None);
            assert_eq!(app.changes_announced(), 1);
        }
    }

    /// Given recovery training, when a new focus is set, then the agent hears which focus took effect.
    #[test]
    fn the_player_focus_reply_names_the_new_focus() {
        let app = individual_training_app();
        let reply = training_set_player_focus(
            app.ctx.clone(),
            "team1-player-0".into(),
            Some(&serde_json::json!("Technical")),
        )
        .unwrap();
        assert_eq!(
            app.game().players[0].training_focus,
            Some(TrainingFocus::Technical)
        );
        assert_eq!(reply.focus.as_deref(), Some("Technical"));
        assert_eq!(app.changes_announced(), 1);
    }

    /// Given two clubs, when the agent sets training, then the reply matches the managed club.
    #[test]
    fn the_training_reply_names_the_focus_and_intensity_in_use() {
        let app = training_app();
        let reply = training_set_focus_intensity(app.ctx.clone(), "Technical".into(), "Low".into())
            .unwrap();

        let game = app.game();
        let club = &game.teams[1];
        assert_eq!(club.training_focus, TrainingFocus::Technical);
        assert_eq!(club.training_intensity, TrainingIntensity::Low);
        assert_eq!(reply.focus, "Technical");
        assert_eq!(reply.intensity, "Low");
        assert_eq!(app.changes_announced(), 1);
    }

    /// Given two clubs, when the agent changes the week, then the reply names the new schedule.
    #[test]
    fn the_schedule_reply_names_the_week_in_use() {
        let app = training_app();
        let reply = training_set_schedule(app.ctx.clone(), "Intense".into()).unwrap();

        assert_eq!(
            app.game().teams[1].training_schedule,
            TrainingSchedule::Intense
        );
        assert_eq!(reply.schedule, "Intense");
        assert_eq!(app.changes_announced(), 1);
    }

    /// The change fails with `error`, writes nothing and announces nothing.
    fn assert_refused(
        error: &str,
        change: impl FnOnce(Arc<McpContext<tauri::test::MockRuntime>>) -> Result<(), String>,
    ) {
        let app = training_app();
        let revision = app.game().revision;
        assert_eq!(change(app.ctx.clone()), Err(error.to_string()));
        assert_eq!(app.game().revision, revision);
        assert_eq!(app.changes_announced(), 0);
    }

    /// Given a club, when the agent misspells the focus, then no write or announcement occurs.
    #[test]
    fn a_refused_focus_never_announces_success() {
        assert_refused("be.error.unknownTrainingFocus", |ctx| {
            training_set_focus_intensity(ctx, "Speed".into(), "High".into()).map(drop)
        });
    }

    /// Given a club, when the agent misspells the intensity, then no write or announcement occurs.
    #[test]
    fn a_refused_intensity_never_announces_success() {
        assert_refused("be.error.unknownTrainingIntensity", |ctx| {
            training_set_focus_intensity(ctx, "Recovery".into(), "Hard".into()).map(drop)
        });
    }

    /// Given a club, when the agent asks for six training groups, then it keeps the groups it had and
    /// nothing is announced. The count is checked against the club's own groups inside the write, which
    /// raises the revision even when it refuses.
    #[test]
    fn a_sixth_training_group_never_announces_success() {
        let group = |index: usize| {
            serde_json::json!({
                "id": format!("group-{index}"),
                "name": format!("Group {index}"),
                "focus": "Physical",
                "player_ids": [],
            })
        };
        let six: Vec<_> = (0..6).map(group).collect();
        let groups_json = serde_json::to_string(&six).unwrap();
        let app = training_app();
        let before = app.game().teams[1].training_groups.len();

        assert_eq!(
            training_set_groups(app.ctx.clone(), groups_json).map(drop),
            Err("be.error.tooManyTrainingGroups?max=5".to_string())
        );

        assert_eq!(app.game().teams[1].training_groups.len(), before);
        assert_eq!(app.changes_announced(), 0);
    }

    /// Given a club, when the agent misspells the schedule, then no write or announcement occurs.
    #[test]
    fn a_refused_schedule_never_announces_success() {
        assert_refused("be.error.unknownTrainingSchedule", |ctx| {
            training_set_schedule(ctx, "Hard".into()).map(drop)
        });
    }
}
