//! MCP tool implementations: game

use mcp_results::game::{
    GameCreated, GameSaved, ReturnedToMenu, SaveDeleted, SaveList, SaveLoaded, SaveSummary,
    TeamSelected, WorldDatabase, WorldDatabases, WorldExported,
};

use crate::mcp_server::context::McpContext;
use std::sync::Arc;
use tauri::Manager as TauriManager;

// ─── game_list_saves ────────────────────────────────────────────────────────

pub fn game_list_saves(ctx: Arc<McpContext>) -> Result<SaveList, String> {
    let mut sm = ctx
        .save_manager_state
        .0
        .lock()
        .map_err(|_| crate::SAVE_MANAGER_UNAVAILABLE_ERROR.to_string())?;
    let saves = sm.load_saves()?;

    Ok(SaveList {
        saves: saves
            .into_iter()
            .map(|save| SaveSummary {
                id: save.id,
                manager_name: save.manager_name,
                last_played_at: save.last_played_at,
            })
            .collect(),
    })
}

// ─── game_delete_save ───────────────────────────────────────────────────────

// ─── game_save ──────────────────────────────────────────────────────────────

pub fn game_save(ctx: Arc<McpContext>) -> Result<GameSaved, String> {
    crate::application::live_session::ensure_idle(&ctx.state_manager)?;
    let save_id = ctx
        .state_manager
        .get_save_id()
        .ok_or("be.error.noActiveSaveSession")?;
    {
        let mut sm = ctx
            .save_manager_state
            .0
            .lock()
            .map_err(|_| crate::SAVE_MANAGER_UNAVAILABLE_ERROR.to_string())?;
        crate::commands::util::persist_active_game(
            &ctx.state_manager,
            &mut sm,
            ofm_core::state::Career::Active,
        )?;
    }
    let date = ctx
        .state_manager
        .get_game(|game| game.clock.current_date.format("%d %B %Y").to_string())
        .unwrap_or_default();

    Ok(GameSaved { save_id, date })
}

// ─── squad_set_starting_xi ─────────────────────────────────────────────────

// ─── game_new ───────────────────────────────────────────────────────────────

pub fn game_new(
    ctx: Arc<McpContext>,
    request: crate::commands::game::McpNewCareer<'_>,
) -> Result<GameCreated, String> {
    let created = create_career(&ctx.state_manager, &ctx.save_manager_state, &request)?;
    {
        use tauri::Emitter;
        let _ = ctx.app_handle.emit("game-state-changed", ());
    }
    Ok(created)
}

fn create_career(
    state_manager: &ofm_core::state::StateManager,
    save_manager_state: &crate::SaveManagerState,
    request: &crate::commands::game::McpNewCareer<'_>,
) -> Result<GameCreated, String> {
    let blank = |name: Option<&str>| name.is_some_and(|name| name.trim().is_empty());
    if blank(request.manager_first_name) || blank(request.manager_last_name) {
        return Err("be.error.createManager.nameRequired".to_string());
    }
    if blank(request.manager_nationality) {
        return Err("be.error.createManager.nationalityRequired".to_string());
    }

    let save_id =
        crate::commands::game::start_career_for_mcp(state_manager, save_manager_state, request)?;
    Ok(GameCreated {
        manager_first_name: request.manager_first_name.unwrap_or("Agent").to_string(),
        manager_last_name: request.manager_last_name.unwrap_or("Manager").to_string(),
        nationality: request.manager_nationality.unwrap_or("England").to_string(),
        save_id,
    })
}

// ─── game_select_team ───────────────────────────────────────────────────────

// ─── game_select_team ───────────────────────────────────────────────────────

/// Why an agent cannot take this club, if it cannot. Only this tool refuses a manager who has a
/// club: the screen never offers them the choice.
fn check_club_choice(game: &ofm_core::game::Game, team_id: &str) -> Result<(), String> {
    if game.manager.team_id.is_some() {
        return Err("be.error.mcp.teamAlreadyAssigned".to_string());
    }
    if !game.teams.iter().any(|team| team.id == team_id) {
        return Err("be.error.teamNotFound".to_string());
    }
    Ok(())
}

pub fn game_select_team<R: tauri::Runtime>(
    ctx: Arc<McpContext<R>>,
    team_id: String,
) -> Result<TeamSelected, String> {
    // Asked before the save manager is waited for, so a refusal neither waits for a save in
    // progress nor reads as a save problem.
    ctx.state_manager
        .get_game(|game| check_club_choice(game, &team_id))
        .ok_or_else(|| "be.error.noActiveGameSession".to_string())??;
    let mut sm = ctx
        .save_manager_state
        .0
        .lock()
        .map_err(|_| crate::SAVE_MANAGER_UNAVAILABLE_ERROR.to_string())?;
    let (_, save_id) = crate::commands::game::select_team_internal(
        &ctx.state_manager,
        &mut sm,
        &team_id,
        crate::commands::game::CareerScope::default(),
        // Asked again: the manager may have taken a club while this call waited.
        |game| check_club_choice(game, &team_id),
    )?;
    drop(sm);

    {
        use tauri::Emitter;
        let _ = ctx.app_handle.emit("game-state-changed", ());
    }

    Ok(TeamSelected { save_id })
}

// ─── game_load_save ─────────────────────────────────────────────────────────

// ─── game_load_save ─────────────────────────────────────────────────────────

pub fn game_load_save<R: tauri::Runtime>(
    ctx: Arc<McpContext<R>>,
    save_id: String,
) -> Result<SaveLoaded, String> {
    let mut sm = ctx
        .save_manager_state
        .0
        .lock()
        .map_err(|_| crate::SAVE_MANAGER_UNAVAILABLE_ERROR.to_string())?;
    let manager_name =
        crate::commands::game::load_game_internal(&ctx.state_manager, &mut sm, save_id.clone())?;

    {
        use tauri::Emitter;
        let _ = ctx.app_handle.emit("game-state-changed", ());
    }

    Ok(SaveLoaded {
        save_id,
        manager_name,
        date: ctx
            .state_manager
            .get_game(|g| g.clock.current_date.format("%d %B %Y").to_string())
            .unwrap_or_default(),
    })
}

// ─── game_exit ──────────────────────────────────────────────────────────────

pub fn game_exit(ctx: Arc<McpContext>) -> Result<ReturnedToMenu, String> {
    let mut sm = ctx
        .save_manager_state
        .0
        .lock()
        .map_err(|_| crate::SAVE_MANAGER_UNAVAILABLE_ERROR.to_string())?;
    let saved = crate::application::saving::exit_to_menu(&ctx.state_manager, &mut sm)?;
    drop(sm);

    {
        use tauri::Emitter;
        let _ = ctx.app_handle.emit("game-state-changed", ());
    }

    Ok(ReturnedToMenu { saved })
}

// ─── game_export_world ──────────────────────────────────────────────────────

/// Safe export that writes to the app-controlled data directory.
/// The filename is auto-generated from the current date.
pub fn game_export_world_safe(ctx: Arc<McpContext>) -> Result<WorldExported, String> {
    let app_data_dir = ctx
        .app_handle
        .path()
        .app_data_dir()
        .map_err(|_| "Could not resolve app data directory".to_string())?;

    let date = ctx
        .state_manager
        .get_game(|g| g.clock.current_date.format("%Y%m%d").to_string())
        .unwrap_or_else(|| "unknown".to_string());

    let filename = format!("world_export_{}.json", date);
    let export_path = app_data_dir.join(&filename);

    crate::commands::world::export_world_database_internal(&ctx.state_manager, &export_path)?;

    Ok(WorldExported {
        path: export_path.display().to_string(),
    })
}

// ─── game_delete_save ───────────────────────────────────────────────────────

pub fn game_delete_save<R: tauri::Runtime>(
    ctx: Arc<McpContext<R>>,
    save_id: String,
) -> Result<SaveDeleted, String> {
    // Prevent deleting the currently active save
    if let Some(active_id) = ctx.state_manager.get_save_id() {
        if active_id == save_id {
            return Err("be.error.mcp.cannotDeleteActiveSave".to_string());
        }
    }

    let mut sm = ctx
        .save_manager_state
        .0
        .lock()
        .map_err(|_| crate::SAVE_MANAGER_UNAVAILABLE_ERROR.to_string())?;
    let deleted =
        crate::commands::game::delete_save_internal(&ctx.state_manager, &mut sm, &save_id)?;
    if !deleted {
        return Err("be.error.saveNotFound".to_string());
    }
    drop(sm);

    {
        use tauri::Emitter;
        let _ = ctx.app_handle.emit("game-state-changed", ());
    }

    Ok(SaveDeleted { save_id })
}

// ─── game_list_world_databases ──────────────────────────────────────────────

pub fn game_list_world_databases(ctx: Arc<McpContext>) -> Result<WorldDatabases, String> {
    let databases = crate::commands::world::list_world_databases(ctx.app_handle.clone())?;

    Ok(WorldDatabases {
        databases: databases
            .into_iter()
            .map(|db| WorldDatabase {
                id: db.id,
                name: db.name,
                team_count: db.team_count,
                player_count: db.player_count,
                source: db.source,
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::game::testkit::{make_bootstrap_test_game, sample_stats_state};
    use crate::mcp_server::tools_impl::testkit::{context, stats_json, McpTestApp};
    use chrono::DateTime;
    use ofm_core::clock::GameClock;
    use ofm_core::game::Game;
    use ofm_core::state::StateManager;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tauri::Listener;

    fn save_manager_in(directory: &std::path::Path) -> db::save_manager::SaveManager {
        db::save_manager::SaveManager::init(directory).expect("save manager")
    }

    fn create_save(save_manager: &mut db::save_manager::SaveManager) -> String {
        let manager = domain::manager::Manager::new(
            "manager-1".to_string(),
            "Test".to_string(),
            "Manager".to_string(),
            "1990-01-01".to_string(),
            "ENG".to_string(),
        );
        let start_date = DateTime::parse_from_rfc3339("2026-01-01T00:00:00Z")
            .expect("fixed test date")
            .with_timezone(&chrono::Utc);
        let game = Game::new(
            GameClock::new(start_date),
            manager,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        );
        save_manager
            .create_save(&game, "Test save")
            .expect("create test save")
    }

    /// Given a save manager without `missing`, when MCP deletion is requested, then it refuses and emits no change event.
    #[test]
    fn a_missing_save_is_not_reported_as_deleted() {
        let directory = tempfile::tempdir().expect("temporary save directory");
        let save_manager = save_manager_in(directory.path());
        let app = tauri::test::mock_app();
        let event_count = Arc::new(AtomicUsize::new(0));
        let observed_count = Arc::clone(&event_count);
        let listener = app.handle().listen("game-state-changed", move |_| {
            observed_count.fetch_add(1, Ordering::SeqCst);
        });
        let result = game_delete_save(
            context(&app, StateManager::new(), save_manager),
            "missing".to_string(),
        );
        app.handle().unlisten(listener);

        assert!(matches!(result, Err(error) if error == "be.error.saveNotFound"));
        assert_eq!(event_count.load(Ordering::SeqCst), 0);
    }

    /// Given an existing saved game, when MCP deletion is requested, then the save is removed and a change event is emitted.
    #[test]
    fn an_existing_save_is_deleted_and_notifies_the_game() {
        let directory = tempfile::tempdir().expect("temporary save directory");
        let mut save_manager = save_manager_in(directory.path());
        let save_id = create_save(&mut save_manager);
        let app = tauri::test::mock_app();
        let event_count = Arc::new(AtomicUsize::new(0));
        let observed_count = Arc::clone(&event_count);
        let listener = app.handle().listen("game-state-changed", move |_| {
            observed_count.fetch_add(1, Ordering::SeqCst);
        });
        let context = context(&app, StateManager::new(), save_manager);

        let result = game_delete_save(Arc::clone(&context), save_id.clone());
        app.handle().unlisten(listener);

        assert_eq!(result.expect("existing save deletion").save_id, save_id);
        assert!(context
            .save_manager_state
            .0
            .lock()
            .expect("save manager lock")
            .load_saves()
            .expect("load saves")
            .is_empty());
        assert_eq!(event_count.load(Ordering::SeqCst), 1);
    }

    /// A generated career whose manager has not chosen a club, installed as the active game.
    fn app_choosing_a_club(save_id: Option<String>) -> McpTestApp {
        let app = McpTestApp::new(StateManager::new());
        let mut game = make_bootstrap_test_game();
        game.manager.team_id = None;
        crate::application::career::install_career(
            &app.ctx.state_manager,
            game,
            sample_stats_state(),
            save_id,
        );
        app
    }

    /// Leaves the save manager's lock poisoned, as a panic while saving would.
    fn break_the_save_manager(app: &McpTestApp) {
        let saves = Arc::clone(&app.ctx.save_manager_state);
        let panicked = std::thread::spawn(move || {
            let _held = saves.0.lock().expect("save manager lock");
            panic!("a panic while saving, on purpose");
        })
        .join();
        assert!(panicked.is_err());
    }

    /// Given a save manager that cannot be used, and no game, a manager who has a club, or a club
    ///       that does not exist
    /// When the agent chooses a club
    /// Then the reason is the one that is about the request, not the save manager's
    #[test]
    fn a_club_choice_is_refused_before_the_save_manager_is_asked() {
        let mut managed = make_bootstrap_test_game();
        managed.manager.hire("team1".to_string());
        for (app, club, reason) in [
            (
                McpTestApp::new(StateManager::new()),
                "team1",
                "be.error.noActiveGameSession",
            ),
            (
                McpTestApp::with_game(managed),
                "team2",
                "be.error.mcp.teamAlreadyAssigned",
            ),
            (
                app_choosing_a_club(None),
                "nowhere",
                "be.error.teamNotFound",
            ),
        ] {
            break_the_save_manager(&app);

            let refused = game_select_team(Arc::clone(&app.ctx), club.to_string());

            assert_eq!(refused.err().as_deref(), Some(reason));
        }
    }

    /// Given an agent's club choice waiting for the save manager
    /// When the manager is hired by a club before it gets through
    /// Then the choice is refused, the manager keeps that club and nothing is saved.
    #[test]
    fn a_manager_hired_while_the_choice_waits_keeps_that_club() {
        let app = app_choosing_a_club(None);
        let held = app
            .ctx
            .save_manager_state
            .0
            .lock()
            .expect("save manager lock");
        let ctx = Arc::clone(&app.ctx);
        let choice = std::thread::spawn(move || game_select_team(ctx, "team2".to_string()));
        // Long enough for the choice to reach the lock. If it has not, it is refused all the same.
        std::thread::sleep(std::time::Duration::from_millis(300));

        app.ctx
            .state_manager
            .update_game_for(ofm_core::state::Career::Active, |game| {
                game.manager.hire("team1".to_string());
            })
            .expect("an active game");
        drop(held);

        let refused = choice.join().expect("the choice does not panic");
        assert_eq!(
            refused.err().as_deref(),
            Some("be.error.mcp.teamAlreadyAssigned")
        );
        assert_eq!(app.game().manager.team_id.as_deref(), Some("team1"));
        assert_eq!(save_count(&app), 0);
    }

    fn save_count(app: &McpTestApp) -> usize {
        app.ctx
            .save_manager_state
            .0
            .lock()
            .expect("save manager lock")
            .load_saves()
            .expect("load saves")
            .len()
    }

    /// Given a clubless career that was never saved
    /// When an agent takes a club
    /// Then the reply names the new save, which is the active one and holds the club on disk, the
    ///      career's statistics are kept in memory and on disk, and the screens are told once.
    #[test]
    fn taking_a_club_saves_the_career_and_names_its_save() {
        let app = app_choosing_a_club(None);

        let chosen = game_select_team(Arc::clone(&app.ctx), "team1".to_string()).expect("a club");

        assert_eq!(
            app.ctx.state_manager.get_save_id().as_deref(),
            Some(chosen.save_id.as_str())
        );
        assert_eq!(app.game().manager.team_id.as_deref(), Some("team1"));
        let saved = app.saved_game(&chosen.save_id);
        assert_eq!(saved.manager.team_id.as_deref(), Some("team1"));
        assert_eq!(app.stats(), stats_json(&sample_stats_state()));
        assert_eq!(
            app.saved_stats(&chosen.save_id),
            stats_json(&sample_stats_state())
        );
        assert_eq!(app.changes_announced(), 1);
    }

    /// Given a clubless career loaded from a save
    /// When an agent takes a club
    /// Then the club goes into that save, and no second save is made.
    #[test]
    fn taking_a_club_in_a_loaded_career_keeps_its_save() {
        let app = McpTestApp::new(StateManager::new());
        let mut game = make_bootstrap_test_game();
        game.manager.team_id = None;
        let save_id = app
            .ctx
            .save_manager_state
            .0
            .lock()
            .expect("save manager lock")
            .create_save(&game, "Clubless")
            .expect("create save");
        crate::application::career::install_career(
            &app.ctx.state_manager,
            game,
            sample_stats_state(),
            Some(save_id.clone()),
        );

        let chosen = game_select_team(Arc::clone(&app.ctx), "team1".to_string()).expect("a club");

        assert_eq!(chosen.save_id, save_id);
        assert_eq!(save_count(&app), 1);
        let saved = app.saved_game(&save_id);
        assert_eq!(saved.manager.team_id.as_deref(), Some("team1"));
    }

    /// Given an agent that already manages a club
    /// When it takes another through this tool
    /// Then it is refused, keeps its club, nothing is saved and the screens are not told.
    #[test]
    fn a_manager_with_a_club_cannot_take_another() {
        let mut game = make_bootstrap_test_game();
        game.manager.hire("team1".to_string());
        let app = McpTestApp::with_game(game);

        let refused = game_select_team(Arc::clone(&app.ctx), "team2".to_string());

        assert_eq!(
            refused.err().as_deref(),
            Some("be.error.mcp.teamAlreadyAssigned")
        );
        assert_eq!(app.game().manager.team_id.as_deref(), Some("team1"));
        assert_eq!(save_count(&app), 0);
        assert_eq!(app.changes_announced(), 0);
    }

    /// Given a clubless career
    /// When an agent takes a club that does not exist
    /// Then it is refused, the career stays clubless and nothing is saved.
    #[test]
    fn taking_an_unknown_club_leaves_the_career_clubless() {
        let app = app_choosing_a_club(None);

        let refused = game_select_team(Arc::clone(&app.ctx), "nowhere".to_string());

        assert_eq!(refused.err().as_deref(), Some("be.error.teamNotFound"));
        assert_eq!(app.game().manager.team_id, None);
        assert_eq!(save_count(&app), 0);
        assert_eq!(app.changes_announced(), 0);
    }

    /// Given no active game
    /// When an agent takes a club
    /// Then it is told there is no session.
    #[test]
    fn taking_a_club_needs_an_active_game() {
        let app = McpTestApp::new(StateManager::new());

        let refused = game_select_team(Arc::clone(&app.ctx), "team1".to_string());

        assert_eq!(
            refused.err().as_deref(),
            Some("be.error.noActiveGameSession")
        );
    }

    /// Given a save on disk and another career in memory
    /// When an agent loads the save
    /// Then the reply names the save, its manager and its date, that career is the active one with
    ///      its save id and its own statistics, and the screens are told once.
    #[test]
    fn loading_a_save_makes_it_the_active_career() {
        let app = app_choosing_a_club(Some("another-save".to_string()));
        let mut game = make_bootstrap_test_game();
        game.manager.first_name = "Robin".to_string();
        game.manager.hire("team2".to_string());
        let mut robins_stats = sample_stats_state();
        robins_stats.player_matches[0].goals = 3;
        let save_id = app
            .ctx
            .save_manager_state
            .0
            .lock()
            .expect("save manager lock")
            .create_save_with_stats(&game, &robins_stats, "Robin's career")
            .expect("create save");

        let loaded = game_load_save(Arc::clone(&app.ctx), save_id.clone()).expect("loads");

        assert_eq!(
            loaded,
            SaveLoaded {
                save_id: save_id.clone(),
                manager_name: "Robin Manager".to_string(),
                date: "01 July 2032".to_string(),
            }
        );
        assert_eq!(app.game().manager.team_id.as_deref(), Some("team2"));
        assert_eq!(app.ctx.state_manager.get_save_id(), Some(save_id));
        assert_eq!(app.stats(), stats_json(&robins_stats));
        assert_eq!(app.changes_announced(), 1);
    }

    /// Given an active career
    /// When an agent loads a save that does not exist
    /// Then it is refused, and the active career and its save id stay as they were.
    #[test]
    fn loading_a_missing_save_keeps_the_active_career() {
        let app = app_choosing_a_club(Some("own-save".to_string()));
        let token = app.game().career_token;

        let refused = game_load_save(Arc::clone(&app.ctx), "missing".to_string());

        assert_eq!(
            refused.err().as_deref(),
            Some("be.error.saveNotFound?saveId=missing")
        );
        assert_eq!(app.game().career_token, token);
        assert_eq!(
            app.ctx.state_manager.get_save_id().as_deref(),
            Some("own-save")
        );
        assert_eq!(app.changes_announced(), 0);
    }
}
