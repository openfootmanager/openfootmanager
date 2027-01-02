//! MCP tool implementations: game

use mcp_results::game::{
    GameCreated, GameSaved, ReturnedToMenu, SaveDeleted, SaveList, SaveLoaded, SaveSummary,
    TeamPreview, TeamSelected, WorldDatabase, WorldDatabases, WorldExported,
};
use ofm_core::career_stage::{career_stage, CareerStage};

use crate::mcp_server::context::McpContext;
use std::sync::Arc;
use tauri::Manager as TauriManager;

// ─── game_list_saves ────────────────────────────────────────────────────────

pub fn game_list_saves<R: tauri::Runtime>(ctx: Arc<McpContext<R>>) -> Result<SaveList, String> {
    let mut sm = ctx
        .save_manager_state
        .0
        .lock()
        .map_err(|_| crate::SAVE_MANAGER_UNAVAILABLE_ERROR.to_string())?;
    // Shares the Tauri command's `_internal` so the agent sees the same in-game
    // progress the Load Game list shows, from one code path.
    let saves = crate::commands::game::get_saves_internal(&mut sm)?;

    Ok(SaveList {
        saves: saves
            .into_iter()
            .map(|view| SaveSummary {
                id: view.entry.id,
                manager_name: view.entry.manager_name,
                last_played_at: view.entry.last_played_at,
                game_date: view.game_date,
                days_elapsed: view.days_elapsed,
            })
            .collect(),
    })
}

// ─── game_delete_save ───────────────────────────────────────────────────────

// ─── game_save ──────────────────────────────────────────────────────────────

pub fn game_save<R: tauri::Runtime>(ctx: Arc<McpContext<R>>) -> Result<GameSaved, String> {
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
        .get_game(|game| game.clock.today().to_english_padded())
        .unwrap_or_default();

    Ok(GameSaved { save_id, date })
}

// ─── squad_set_starting_xi ─────────────────────────────────────────────────

// ─── game_new ───────────────────────────────────────────────────────────────

pub fn game_new<R: tauri::Runtime>(
    ctx: Arc<McpContext<R>>,
    request: crate::commands::game::McpNewCareer<'_>,
) -> Result<GameCreated, String> {
    let career = crate::commands::game::start_career_for_mcp(
        &ctx.state_manager,
        &ctx.save_manager_state,
        &request,
    )?;

    {
        use tauri::Emitter;
        let _ = ctx.app_handle.emit("game-state-changed", ());
    }

    Ok(GameCreated {
        manager_first_name: career.manager.first_name,
        manager_last_name: career.manager.last_name,
        nationality: career.manager.nationality,
        save_id: career.save_id,
    })
}

// ─── game_select_team ───────────────────────────────────────────────────────

/// Starting a career replaces the club's manager without a job application.
fn check_club_choice(game: &ofm_core::game::Game, team_id: &str) -> Result<(), String> {
    match career_stage(game) {
        CareerStage::AwaitingClub => {}
        CareerStage::Employed => return Err("be.error.mcp.teamAlreadyAssigned".to_string()),
        CareerStage::Unemployed => {
            return Err(
                "You can only choose your first club. Use `jobs_available` to find a vacancy \
                 and `jobs_apply` to apply."
                    .to_string(),
            );
        }
    }
    if !game.teams.iter().any(|team| team.id == team_id) {
        return Err("be.error.teamNotFound".to_string());
    }
    Ok(())
}

/// What the club's board would ask of the agent if the career began there: what
/// `season_board_expectation` then reads. Refused as `game_select_team` refuses the choice.
pub fn game_preview_team<R: tauri::Runtime>(
    ctx: Arc<McpContext<R>>,
    team_id: String,
) -> Result<TeamPreview, String> {
    preview_team_after_copying(ctx, team_id, || {})
}

/// `once_copied` runs where the game is no longer locked and the preview not yet worked out, so a
/// test can change the career at that moment.
fn preview_team_after_copying<R: tauri::Runtime>(
    ctx: Arc<McpContext<R>>,
    team_id: String,
    once_copied: impl FnOnce(),
) -> Result<TeamPreview, String> {
    // Checked and copied under one lock: the user may choose a club, or load another world, between
    // two.
    let copy = ctx
        .state_manager
        .get_game(|game| check_club_choice(game, &team_id).map(|()| game.clone()))
        .ok_or_else(|| "be.error.noActiveGameSession".to_string())??;
    once_copied();
    let preview = ofm_core::board_preview::career_start_board_preview(copy, &team_id);
    Ok(TeamPreview {
        team_id,
        board_preview: preview.map(super::season::board_preview_result),
    })
}

pub fn game_select_team<R: tauri::Runtime>(
    ctx: Arc<McpContext<R>>,
    team_id: String,
) -> Result<TeamSelected, String> {
    select_team_after_waiting(ctx, team_id, || {})
}

/// `while_waiting` runs where the wait for the save manager is, so a test can change the career
/// at that moment.
fn select_team_after_waiting<R: tauri::Runtime>(
    ctx: Arc<McpContext<R>>,
    team_id: String,
    while_waiting: impl FnOnce(),
) -> Result<TeamSelected, String> {
    // Asked before the save manager is waited for, so a refusal neither waits for a save in
    // progress nor reads as a save problem.
    ctx.state_manager
        .get_game(|game| check_club_choice(game, &team_id))
        .ok_or_else(|| "be.error.noActiveGameSession".to_string())??;
    while_waiting();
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
        // The manager may have taken a job and lost it while this call waited.
        |game| check_club_choice(game, &team_id),
        |_| {},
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
    let manager_name = crate::commands::game::load_game_internal(
        &ctx.state_manager,
        &mut sm,
        save_id.clone(),
        |_| {},
    )?;

    {
        use tauri::Emitter;
        let _ = ctx.app_handle.emit("game-state-changed", ());
    }

    Ok(SaveLoaded {
        save_id,
        manager_name,
        date: ctx
            .state_manager
            .get_game(|g| g.clock.today().to_english_padded())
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
        .get_game(|g| g.clock.today().file_stamp())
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
    use crate::mcp_server::tools_impl::season::jobs_apply;
    use crate::mcp_server::tools_impl::testkit::{context, stats_json, McpTestApp};
    use domain::date::Day;
    use mcp_results::season::JobApplicationOutcome;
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
        let game = Game::new(
            GameClock::new(Day::from_ymd(2026, 1, 1).unwrap().midnight()),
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

    /// Given a career that began on 1 July and is saved on 15 August, and another whose file is gone
    /// When an agent lists the saves
    /// Then the first has that day and the 45 days since it began, and the second has neither
    #[test]
    fn an_agent_sees_how_far_each_readable_save_has_got() {
        let directory = tempfile::tempdir().expect("temporary save directory");
        let mut save_manager = save_manager_in(directory.path());
        let mut game = make_bootstrap_test_game();
        game.clock = GameClock::new(Day::from_ymd(2026, 7, 1).unwrap().midnight());
        game.clock.advance_days(45);
        let played = save_manager
            .create_save(&game, "Played on")
            .expect("the career is saved");
        let gone = create_save(&mut save_manager);
        std::fs::remove_file(save_manager.save_db_path(&gone).expect("its file")).unwrap();
        let app = tauri::test::mock_app();

        let listed = game_list_saves(context(&app, StateManager::new(), save_manager))
            .expect("the saves are listed")
            .saves;

        let progress_of = |id: &str| {
            let save = listed.iter().find(|save| save.id == id).expect("listed");
            (save.game_date.clone(), save.days_elapsed)
        };
        assert_eq!(
            progress_of(&played),
            (Some("2026-08-15T00:00:00+00:00".to_string()), Some(45))
        );
        assert_eq!(progress_of(&gone), (None, None));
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

    fn new_career<'a>(
        first_name: &'a str,
        last_name: &'a str,
        nationality: &'a str,
    ) -> crate::commands::game::McpNewCareer<'a> {
        crate::commands::game::McpNewCareer {
            world_source: None,
            team_id: None,
            manager_first_name: Some(first_name),
            manager_last_name: Some(last_name),
            manager_nationality: Some(nationality),
            options: crate::commands::game::McpCareerOptions {
                seed: Some(7),
                history_depth_years: Some(0),
                ..Default::default()
            },
        }
    }

    /// Given names with spaces around them
    /// When an agent starts a career
    /// Then the reply and the manager have them trimmed, as the screen stores them, and the screens
    ///      are told once.
    #[test]
    fn a_new_career_trims_the_managers_names() {
        let app = McpTestApp::new(StateManager::new());

        let created = game_new(
            Arc::clone(&app.ctx),
            new_career(" Ada ", "Lovelace ", " England"),
        )
        .expect("a career");

        assert_eq!(
            created,
            GameCreated {
                manager_first_name: "Ada".to_string(),
                manager_last_name: "Lovelace".to_string(),
                nationality: "England".to_string(),
                save_id: None,
            }
        );
        let manager = app.game().manager;
        assert_eq!(
            (
                manager.first_name.as_str(),
                manager.last_name.as_str(),
                manager.nationality.as_str()
            ),
            ("Ada", "Lovelace", "England")
        );
        assert_eq!(app.changes_announced(), 1);
    }

    /// Starts a career, naming nobody, from the file of a generated world that comes with a manager.
    /// `past` gives that manager a history at the world's first club, whose id it gets.
    fn open_a_world_with_its_manager(
        app: &McpTestApp,
        past: impl FnOnce(&mut domain::manager::Manager, &str),
    ) -> GameCreated {
        let mut world = ofm_core::generator::generate_world_data_seeded_with(
            7,
            &ofm_core::generator::WorldGenConfig::compact(),
            &ofm_core::generator::DefinitionSources::embedded_only(),
        );
        let mut manager = domain::manager::Manager::new(
            "mgr_user".to_string(),
            "Grace".to_string(),
            "Hopper".to_string(),
            "1980-01-01".to_string(),
            "Scotland".to_string(),
        );
        past(&mut manager, &world.teams[0].id);
        world.managers.push(manager);
        let dir = tempfile::tempdir().expect("a directory");
        let world_file = dir.path().join("world.json");
        std::fs::write(
            &world_file,
            ofm_core::generator::export_world_to_json(&world).expect("a world file"),
        )
        .expect("written");

        game_new(
            Arc::clone(&app.ctx),
            crate::commands::game::McpNewCareer {
                world_source: world_file.to_str(),
                team_id: None,
                manager_first_name: None,
                manager_last_name: None,
                manager_nationality: None,
                options: crate::commands::game::McpCareerOptions {
                    history_depth_years: Some(0),
                    ..Default::default()
                },
            },
        )
        .expect("a career")
    }

    /// Given a world file whose own manager is "Grace Hopper" of Scotland
    /// When an agent starts a career from it and names nobody
    /// Then the reply names the manager the career has, not the default "Agent Manager"
    #[test]
    fn the_reply_names_the_world_files_own_manager() {
        let app = McpTestApp::new(StateManager::new());

        let created = open_a_world_with_its_manager(&app, |_, _| {});

        let manager = app.game().manager;
        assert_eq!(manager.last_name, "Hopper");
        assert_eq!(
            (created.manager_first_name, created.manager_last_name),
            (manager.first_name, manager.last_name)
        );
        assert_eq!(created.nationality, manager.nationality);
    }

    /// Given a world file whose own manager has left a club and has no other
    /// When an agent starts a career from it
    /// Then the career is saved without a club, a club cannot be chosen, and the game can be saved.
    #[test]
    fn a_world_with_an_unemployed_manager_opens_with_a_save() {
        let app = McpTestApp::new(StateManager::new());

        let created = open_a_world_with_its_manager(&app, |manager, club| {
            manager.hire(club.to_string());
            manager.ensure_open_career_entry(club, "Their old club", "2025-07-01");
            manager.fire("2026-06-01");
        });

        let save_id = created.save_id.expect("a save");
        let saved = app.saved_game(&save_id);
        assert_eq!(saved.manager.team_id, None);
        assert_eq!(saved.manager.career_history.len(), 1);
        let club = app.game().teams[0].id.clone();
        assert_job_advice(game_select_team(Arc::clone(&app.ctx), club));
        let kept = game_save(Arc::clone(&app.ctx)).expect("the career can be saved");
        assert_eq!(kept.save_id, save_id);
    }

    /// Given a first or last name of 31 characters
    /// When an agent starts a career with it
    /// Then it is refused for the reason the screen gives, and no career opens.
    #[test]
    fn a_new_career_refuses_a_name_the_screen_would() {
        let too_long = "x".repeat(31);
        for request in [
            new_career(&too_long, "Lovelace", "England"),
            new_career("Ada", &too_long, "England"),
        ] {
            let app = McpTestApp::new(StateManager::new());

            let refused = game_new(Arc::clone(&app.ctx), request);

            assert_eq!(
                refused.err().as_deref(),
                Some("be.error.createManager.nameMaxLength")
            );
            assert!(app.ctx.state_manager.get_game(|_| ()).is_none());
            assert_eq!(app.changes_announced(), 0);
        }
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

    /// Given an agent's club choice that passed the first check and waits for the save manager
    /// When the manager is hired by a club before it gets through
    /// Then the choice is refused, the manager keeps that club, nothing is saved and the screens
    ///      are not told.
    #[test]
    fn a_manager_hired_while_the_choice_waits_keeps_that_club() {
        let app = app_choosing_a_club(None);
        let mut after_hire = None;

        let refused = select_team_after_waiting(Arc::clone(&app.ctx), "team2".to_string(), || {
            app.ctx
                .state_manager
                .update_game_for(ofm_core::state::Career::Active, |game| {
                    game.manager.hire("team1".to_string());
                })
                .expect("an active game");
            after_hire = Some(career_snapshot(&app));
        });

        assert_eq!(
            career_snapshot(&app),
            after_hire.expect("the choice waited")
        );
        assert_eq!(
            refused.err().as_deref(),
            Some("be.error.mcp.teamAlreadyAssigned")
        );
        assert_eq!(app.game().manager.team_id.as_deref(), Some("team1"));
        assert_eq!(save_count(&app), 0);
        assert_eq!(app.changes_announced(), 0);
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

    /// Given a career whose manager has not chosen a club
    /// When an agent reads what a club's board would ask, then takes the club
    /// Then nothing had changed before the choice, and the board asks the place, points, matches
    ///      and wins the preview named
    #[test]
    fn a_club_preview_is_what_the_board_then_asks() {
        use crate::commands::board_preview::tests::world_before_a_career;
        let app = McpTestApp::with_game(world_before_a_career());
        let club = app.game().teams[0].id.clone();

        let preview = game_preview_team(Arc::clone(&app.ctx), club.clone())
            .expect("a club to choose")
            .board_preview
            .expect("its board would set a target");

        assert_eq!(app.game().manager.team_id, None);
        assert_eq!(app.changes_announced(), 0);
        game_select_team(Arc::clone(&app.ctx), club).expect("the club is taken");
        let asked = crate::commands::slices::get_board_expectation_internal(&app.ctx.state_manager)
            .expect("a game is loaded")
            .expect("the board has set a mandate");
        assert_eq!(
            (
                preview.position_target,
                preview.points_floor,
                preview.games,
                preview.expected_wins
            ),
            (
                asked.position_target,
                asked.points_floor,
                asked.games,
                asked.expected_wins
            )
        );
    }

    /// Given an agent's club preview that passed its check
    /// When the manager is hired by a club before the preview is worked out
    /// Then the answer is still what that club's board would have asked at the check, never "no
    ///      target"
    #[test]
    fn a_club_preview_is_worked_out_from_the_game_it_was_checked_on() {
        use crate::commands::board_preview::tests::world_before_a_career;
        let app = McpTestApp::with_game(world_before_a_career());
        let club = app.game().teams[0].id.clone();
        let undisturbed = game_preview_team(Arc::clone(&app.ctx), club.clone());

        let preview = preview_team_after_copying(Arc::clone(&app.ctx), club.clone(), || {
            app.ctx
                .state_manager
                .update_game_for(ofm_core::state::Career::Active, |game| {
                    game.manager.hire(club.clone());
                })
                .expect("an active game");
        });

        assert!(preview
            .as_ref()
            .is_ok_and(|team| team.board_preview.is_some()));
        assert_eq!(preview, undisturbed);
    }

    fn preview_refusal(app: &McpTestApp, club: &str) -> Option<String> {
        game_preview_team(Arc::clone(&app.ctx), club.to_string()).err()
    }

    /// Given no game is open
    /// When an agent reads what a club's board would ask
    /// Then it is refused, as the choice itself would be
    #[test]
    fn a_club_preview_without_a_game_is_refused() {
        let app = McpTestApp::new(StateManager::new());

        let refused = preview_refusal(&app, "team1");

        assert_eq!(refused.as_deref(), Some("be.error.noActiveGameSession"));
    }

    /// Given a manager who has a club
    /// When an agent reads what another club's board would ask
    /// Then it is refused, as the choice itself would be
    #[test]
    fn a_club_preview_for_a_manager_with_a_club_is_refused() {
        let mut managed = make_bootstrap_test_game();
        managed.manager.hire("team1".to_string());
        let app = McpTestApp::with_game(managed);

        let refused = preview_refusal(&app, "team2");

        assert_eq!(refused.as_deref(), Some("be.error.mcp.teamAlreadyAssigned"));
    }

    /// Given a manager who has not chosen a club
    /// When an agent reads what the board of a club that does not exist would ask
    /// Then it is refused, as the choice itself would be
    #[test]
    fn a_preview_of_an_unknown_club_is_refused() {
        let app = app_choosing_a_club(None);

        let refused = preview_refusal(&app, "nowhere");

        assert_eq!(refused.as_deref(), Some("be.error.teamNotFound"));
    }

    fn career_snapshot(app: &McpTestApp) -> serde_json::Value {
        serde_json::json!({
            "game": ofm_core::wire::truthful_value(&app.game()).expect("the full game"),
            "stats": app.stats(),
            "save_id": app.ctx.state_manager.get_save_id(),
            "saves": save_count(app),
            "changes": app.changes_announced(),
        })
    }

    fn sack_manager(game: &mut Game, matches: u32) {
        let date = game
            .clock
            .today()
            .add_days(-7 * i64::from(matches))
            .to_iso();
        ofm_core::job_offers::hire_manager(game, "team1", &date).expect("first job");
        game.manager.career_stats.matches_managed = matches;
        game.manager.career_history[0].matches = matches;
        // A dismissal before the first match needs a stint from before the grace period.
        game.board.stints[0].league_matches_judged = (matches > 0).then_some(matches);
        game.manager.satisfaction = 0;
        game.manager.warning_stage = 2;
        assert!(ofm_core::firing::check_manager_firing(game));
        assert_eq!(game.manager.career_stats.matches_managed, matches);
        assert!(game.manager.career_history[0].end_date.is_some());
    }

    fn assert_job_advice<T: std::fmt::Debug>(refused: Result<T, String>) {
        let error = refused.expect_err("a second club choice");
        assert!(error.contains("jobs_available"), "{error}");
        assert!(error.contains("jobs_apply"), "{error}");
    }

    /// Given a manager sacked before the first match and another club with a manager
    /// When the agent tries to take that club
    /// Then the agent gets advice on applying and the club keeps its manager.
    #[test]
    fn a_sacked_manager_cannot_replace_another_manager() {
        let mut game = make_bootstrap_test_game();
        sack_manager(&mut game, 0);
        ofm_core::ai_hiring::seed_ai_managers(&mut game);
        let incumbent = game
            .manager_of_club("team2")
            .expect("Beta FC has a manager")
            .id
            .clone();
        let app = McpTestApp::with_game(game);
        let before = career_snapshot(&app);

        let refused = game_select_team(Arc::clone(&app.ctx), "team2".into());

        assert_job_advice(refused);
        assert_eq!(app.game().manager_of_club("team2").unwrap().id, incumbent);
        assert_eq!(career_snapshot(&app), before);
    }

    /// Given a manager who was sacked, so the first club is behind them
    /// When an agent reads what another club's board would ask if the career began there
    /// Then it is refused with the advice on applying that the choice itself gives
    #[test]
    fn a_sacked_manager_cannot_preview_a_first_club() {
        let mut game = make_bootstrap_test_game();
        sack_manager(&mut game, 0);
        let app = McpTestApp::with_game(game);

        let preview = game_preview_team(Arc::clone(&app.ctx), "team2".into());
        let choice = game_select_team(Arc::clone(&app.ctx), "team2".into());

        assert_eq!(preview.as_ref().err(), choice.as_ref().err());
        assert_job_advice(preview);
    }

    /// Given a sacked manager and a vacant club willing to hire them
    /// When the agent tries to choose that club and then applies for the job
    /// Then the choice changes nothing and the application succeeds.
    #[test]
    fn a_sacked_manager_must_apply_for_a_vacant_club() {
        let mut game = crate::commands::jobs::tests::state_in_career(2)
            .get_game(Clone::clone)
            .expect("a career with a vacancy");
        game.teams.push(make_bootstrap_test_game().teams.remove(0));
        sack_manager(&mut game, 12);
        let app = McpTestApp::with_game(game);
        let before = career_snapshot(&app);

        let refused = game_select_team(Arc::clone(&app.ctx), "team-9".into());

        assert_job_advice(refused);
        assert_eq!(career_snapshot(&app), before);
        let applied = jobs_apply(Arc::clone(&app.ctx), "team-9".into()).expect("apply for the job");
        assert_eq!(applied.outcome, JobApplicationOutcome::Hired);
        assert_eq!(app.game().manager.team_id.as_deref(), Some("team-9"));
    }

    /// Given a manager who resigned and has yet to take another job
    /// When the agent tries to choose a club
    /// Then the agent gets advice on applying and the career stays unchanged.
    #[test]
    fn a_manager_who_resigned_cannot_choose_another_first_club() {
        let mut game = make_bootstrap_test_game();
        game.manager.hire("team1".into());
        game.manager
            .ensure_open_career_entry("team1", "Alpha FC", "2032-06-01");
        game.manager.fire("2032-07-01");
        game.sync_user_manager_record();
        let app = McpTestApp::with_game(game);
        let before = career_snapshot(&app);

        let refused = game_select_team(Arc::clone(&app.ctx), "team2".into());

        assert_job_advice(refused);
        assert_eq!(career_snapshot(&app), before);
    }

    /// Given an older save with matches on record but no club history
    /// When the agent tries to choose a club
    /// Then the tool refuses before waiting for the save manager and leaves the career unchanged.
    #[test]
    fn past_matches_alone_rule_out_a_first_club_choice_before_the_wait() {
        let mut game = make_bootstrap_test_game();
        game.manager.career_stats.matches_managed = 12;
        game.sync_user_manager_record();
        let app = McpTestApp::with_game(game);
        let before = career_snapshot(&app);
        let mut waited = false;

        let refused = select_team_after_waiting(Arc::clone(&app.ctx), "team2".into(), || {
            waited = true;
        });

        assert!(!waited);
        assert_job_advice(refused);
        assert_eq!(career_snapshot(&app), before);
    }

    /// Given a first choice waiting for the save manager
    /// When the manager takes a job and is sacked during the wait
    /// Then the tool refuses and leaves the career as it was after the sacking.
    #[test]
    fn a_sacking_while_the_choice_waits_rules_out_the_club() {
        let app = app_choosing_a_club(None);
        let mut after_sacking = None;

        let refused = select_team_after_waiting(Arc::clone(&app.ctx), "team2".into(), || {
            app.ctx
                .state_manager
                .update_game_for(ofm_core::state::Career::Active, |game| {
                    sack_manager(game, 0)
                })
                .expect("an active game");
            after_sacking = Some(career_snapshot(&app));
        });

        assert_job_advice(refused);
        assert_eq!(
            career_snapshot(&app),
            after_sacking.expect("the choice waited")
        );
    }

    /// Given a world suggesting one league, when an agent chooses a club in another,
    /// then the game and save follow the same two leagues and regions as the screen.
    #[test]
    fn an_agent_keeps_the_worlds_suggestion_when_choosing_a_club() {
        use ofm_core::generator::{
            export_world_to_json, generate_world_data_seeded_with, DefinitionSources,
            WorldGenConfig,
        };

        let app = McpTestApp::new(StateManager::new());
        let mut config = WorldGenConfig::compact();
        config.opening_year = Some(2031);
        let mut world =
            generate_world_data_seeded_with(7, &config, &DefinitionSources::embedded_only());
        let clubs: Vec<_> = world.teams.iter().map(|team| team.id.clone()).collect();
        let start = Day::from_ymd(2031, 8, 1).unwrap().midnight();
        for (name, region, teams) in [
            ("League A", "europe", &clubs[..2]),
            ("League B", "asia", &clubs[2..4]),
            ("League C", "africa", &clubs[4..]),
        ] {
            let mut league = ofm_core::schedule::generate_league(name, 2031, teams, start);
            league.region_id = Some(region.into());
            world.competitions.push(league);
        }
        let suggested = world.competitions[1].id.clone();
        world.default_followed_competitions = vec![suggested.clone()];
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("world.json");
        std::fs::write(&file, export_world_to_json(&world).unwrap()).unwrap();
        let mut request = new_career("Sam", "Green", "England");
        request.options.start_year = Some(2031);
        request.world_source = Some(file.to_str().unwrap());

        game_new(Arc::clone(&app.ctx), request).unwrap();
        let mut screen = app.game();
        assert_eq!(screen.followed_region_ids, ["asia"]);
        assert_eq!(screen.followed_competition_ids, [suggested.as_str()]);
        let chosen = game_select_team(Arc::clone(&app.ctx), clubs[0].clone()).unwrap();

        let own = world.competitions[0].id.clone();
        let choice = ofm_core::career::CareerScope {
            regions: Some(vec!["asia".into(), "europe".into()]),
            competitions: Some(vec![own.clone(), suggested.clone()]),
        };
        ofm_core::career::begin_career(&mut screen, &clubs[0], choice, Default::default()).unwrap();
        let expected = std::collections::BTreeSet::from([own, suggested]);
        for game in [screen, app.game(), app.saved_game(&chosen.save_id)] {
            assert_eq!(game.followed_region_ids, ["asia", "europe"]);
            assert_eq!(
                std::collections::BTreeSet::from_iter(game.followed_competition_ids),
                expected
            );
        }
    }

    /// Given a new career made by game_new without a club
    /// When the agent chooses the first club
    /// Then the manager takes charge and the tool saves the career at that club.
    #[test]
    fn a_manager_created_without_a_club_can_choose_the_first_club() {
        let app = McpTestApp::new(StateManager::new());
        let created = game_new(
            Arc::clone(&app.ctx),
            new_career("Ada", "Lovelace", "England"),
        )
        .expect("a new career");
        assert_eq!(created.save_id, None);
        let game = app.game();
        assert_eq!(game.manager.team_id, None);
        let club = game.teams.first().expect("a generated club").id.clone();

        let chosen = game_select_team(Arc::clone(&app.ctx), club.clone()).expect("first club");

        assert_eq!(app.game().manager.team_id.as_ref(), Some(&club));
        assert_eq!(app.saved_game(&chosen.save_id).manager.team_id, Some(club));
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
        let before = career_snapshot(&app);

        let refused = game_select_team(Arc::clone(&app.ctx), "team2".to_string());

        assert_eq!(
            refused.err().as_deref(),
            Some("be.error.mcp.teamAlreadyAssigned")
        );
        assert_eq!(app.game().manager.team_id.as_deref(), Some("team1"));
        assert_eq!(career_snapshot(&app), before);
        assert_eq!(save_count(&app), 0);
        assert_eq!(app.changes_announced(), 0);
    }

    /// Given a clubless career
    /// When an agent takes a club that does not exist
    /// Then it is refused, the career stays clubless and nothing is saved.
    #[test]
    fn taking_an_unknown_club_leaves_the_career_clubless() {
        let app = app_choosing_a_club(None);
        let before = career_snapshot(&app);

        let refused = game_select_team(Arc::clone(&app.ctx), "nowhere".to_string());

        assert_eq!(refused.err().as_deref(), Some("be.error.teamNotFound"));
        assert_eq!(career_snapshot(&app), before);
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
        game.manager.refresh_display_name();
        game.manager.hire("team2".to_string());
        let stats = sample_stats_state();
        let mut player = stats.player_matches().next().unwrap().into_owned();
        player.goals = 3;
        let robins_stats = domain::stats::StatsState::from_records(
            vec![player],
            stats.team_matches().map(|r| r.into_owned()).collect(),
        );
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
