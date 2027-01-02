use log::info;
use std::sync::Arc;
use tauri::{ipc::Channel, Manager as TauriManager, State};
use ts_rs::TS;

use db::save_index::SaveEntry;
use domain::date::Day;
use domain::manager::Manager;
use ofm_core::game::Game;
use ofm_core::state::{Career, StateManager};

use crate::commands::util::persist_active_game;
use crate::SaveManagerState;

mod bootstrap;
mod helpers;
mod startup;
mod validation;
mod world_build;
mod world_load;

// Private globs, so a submodule's items need only `pub(super)` to be reachable
// from here and from the tests below. The names the rest of the crate calls are
// re-exported explicitly, and they are the only promise this module makes.
// No private glob for `bootstrap`: everything this module still calls is
// something `mcp_server/tools_impl/game.rs` drives a whole career opening
// through, so it needs a real path anyway.
pub(crate) use bootstrap::{delete_save_internal, persist_chosen_club};
#[cfg(feature = "mcp")]
pub(crate) use bootstrap::{
    start_career_for_mcp, McpCareerOptions, McpNewCareer, AUTO_START_NEEDS_CLUB_ERROR,
};
pub(crate) use helpers::{
    default_save_name, first_package_error_message, map_save_manager_lock_error, second_career_name,
};
use ofm_core::career::begin_career_with_progress;
pub(crate) use ofm_core::career::CareerScope;
use ofm_core::turn::missed_days::Progress;
use ofm_core::world::*;
pub use startup::MANAGER_NAME_MAX_LENGTH;
use startup::*;
use world_build::*;
use world_load::*;
// Public, unlike the others: these are `#[tauri::command]`s and the types in
// their signatures. `commands/mod.rs` re-exports them again for the invoke
// handler in `lib.rs`, so the path must stay `crate::commands::<name>`.
pub use validation::*;

/// What a career start asks of the app's environment, resolved once by the command so the rest of
/// it can be driven without a Tauri handle.
pub(crate) struct StartEnvironment {
    /// Where installed packages live. Only read when packages are asked for, so failing to find it
    /// matters only then.
    pub(crate) packages_dir: Result<std::path::PathBuf, String>,
    /// Where a package's artwork is kept, when that is known.
    pub(crate) asset_root: Option<std::path::PathBuf>,
    pub(crate) sources: ofm_core::generator::DefinitionSources,
}

/// What the player chose on the create-manager and world screens.
pub(crate) struct NewGameRequest {
    pub(crate) first_name: String,
    pub(crate) last_name: String,
    pub(crate) dob: String,
    pub(crate) nationality: String,
    pub(crate) startup_options: Option<RawStartupOptions>,
    /// "random" (default) or a file path to a JSON world database.
    pub(crate) world_source: Option<String>,
    pub(crate) competition_definitions_json: Option<String>,
    pub(crate) package_ids: Option<Vec<String>>,
}

/// Step 1: Create manager + generate world. No team assigned yet.
/// Returns the Game object so the frontend can show team selection.
/// world_source: "random" (default) or a file path to a JSON world database.
///
/// `on_progress` hears of each day played of the seasons before the career, and nothing when the world
/// gets no past.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn start_new_game(
    state: State<'_, Arc<StateManager>>,
    app_handle: tauri::AppHandle,
    first_name: String,
    last_name: String,
    dob: String,
    nationality: String,
    startup_options: Option<RawStartupOptions>,
    world_source: Option<String>,
    competition_definitions_json: Option<String>,
    package_ids: Option<Vec<String>>,
    on_progress: Channel<Progress>,
) -> Result<Game, String> {
    let environment = StartEnvironment {
        packages_dir: app_handle
            .path()
            .app_data_dir()
            .map(|dir| dir.join("packages"))
            .map_err(|e| e.to_string()),
        asset_root: crate::commands::world::package_assets_dir(&app_handle).ok(),
        sources: definition_sources(&app_handle),
    };
    start_new_game_internal(
        &state,
        NewGameRequest {
            first_name,
            last_name,
            dob,
            nationality,
            startup_options,
            world_source,
            competition_definitions_json,
            package_ids,
        },
        &environment,
        shown_on(on_progress, "start_new_game"),
    )
}

/// Validates the request, builds the world and opens the career, installing it as the active game.
/// Everything the command does except reading the app's directories, so a test can drive it.
pub(crate) fn start_new_game_internal(
    state: &StateManager,
    request: NewGameRequest,
    environment: &StartEnvironment,
    mut on_progress: impl FnMut(Progress) + Send,
) -> Result<Game, String> {
    let NewGameRequest {
        first_name,
        last_name,
        dob,
        nationality,
        startup_options,
        world_source,
        competition_definitions_json,
        package_ids,
    } = request;
    // Before any validation can return — see `StartRequestSummary` for why, and for what it omits.
    log::info!(
        "[cmd] start_new_game {}",
        startup::StartRequestSummary {
            first_name: &first_name,
            last_name: &last_name,
            dob: &dob,
            nationality: &nationality,
            startup_options: startup_options.as_ref(),
            world_source: world_source.as_deref(),
            package_ids: package_ids.as_deref(),
        }
        .describe()
    );

    // Validate inputs
    let ManagerIdentity {
        first_name,
        last_name,
        nationality,
    } = manager_identity(&first_name, &last_name, &nationality)?;

    // Validate DOB against the selected career start date.
    let birth_date = Day::parse_lenient(&dob)
        .ok_or_else(|| "be.error.createManager.invalidDobFormat".to_string())?;

    let startup_options = normalize_startup_options(startup_options)?;
    let opening_year = u32::try_from(startup_options.start_year).ok();
    let (mut world, package_lockfile, authored_reputations) =
        if let Some(ids) = package_ids.as_deref().filter(|ids| !ids.is_empty()) {
            let packages_dir = environment.packages_dir.clone()?;
            // The career start year wins over the package's declared `baseYear`:
            // squads must be aged against the clock the player actually gets.
            load_world_data_from_package_ids(
                &packages_dir,
                ids,
                opening_year,
                environment.asset_root.as_deref(),
                &environment.sources,
            )?
        } else {
            let (world, authored) =
                load_world_data(world_source.as_deref(), opening_year, &environment.sources)?;
            (world, vec![], authored)
        };

    // Competitions are resolved, here and below, with clubs ranked by the package's authored
    // reputations; a world that did not come from a package has none and ranks by its own.
    let reputation_basis = ofm_core::generator::ReputationBasis::Authored(&authored_reputations);

    // Layer a user-picked standalone definition file onto the world. It is
    // validated strictly; the UI has already shown any details via
    // validate_competition_definitions.
    if let Some(json) = &competition_definitions_json {
        let file = parse_competition_definitions(json)?;
        if !validate_against_world(&file, &world, reputation_basis).is_empty() {
            return Err("be.error.competitionDef.invalidStandalone".to_string());
        }
        world.competition_definitions = Some(file);
    }

    let clock = game_clock_for_world(&startup_options, &world.metadata)?;
    let is_non_random = package_ids.as_deref().is_some_and(|ids| !ids.is_empty())
        || matches!(world_source.as_deref(), Some(source) if source != "random");
    check_manager_age(birth_date, &clock)?;

    let manager = Manager::new(
        "mgr_user".to_string(),
        first_name,
        last_name,
        dob,
        nationality,
    );
    info!(
        "[cmd] start_new_game: {} {} (nationality={}, start_year={}, start_phase={}, history_depth_years={}, world_source={:?})",
        manager.first_name,
        manager.last_name,
        manager.nationality,
        startup_options.start_year,
        startup_options.start_phase.as_str(),
        startup_options.history_depth_years,
        world_source
    );

    // An imported world (a package or a world file) is made ready for a career as it is built, by
    // the one preparation `ofm_core` owns; a generated one is built as it is.
    let build = if is_non_random {
        build_game_from_imported_world_ranked
    } else {
        build_game_from_world_data_ranked
    };
    let built = build(
        clock,
        manager,
        &startup_options,
        world,
        reputation_basis,
        &mut on_progress,
    );
    Ok(install_new_game(state, built, package_lockfile))
}

/// Installs a freshly built game as the active career, and returns it as the screen must hold it
/// (with the career's token).
fn install_new_game(
    state: &StateManager,
    (mut new_game, stats_state): (Game, domain::stats::StatsState),
    package_lockfile: Vec<ofm_core::generator::PackageLock>,
) -> Game {
    new_game.package_lockfile = package_lockfile;
    info!(
        "[cmd] start_new_game: world generated with {} teams, {} players, {} staff",
        new_game.teams.len(),
        new_game.players.len(),
        new_game.staff.len()
    );
    crate::application::career::install_career_for_screen(
        state,
        new_game,
        stats_state,
        None,
        crate::application::live_session::operation(),
    )
}

/// Step 2: User picks a team. Assigns manager, generates welcome message, saves to DB.
///
/// `on_progress` hears of each day the career opened too late for, as its matches are played, and
/// nothing when it missed none.
#[tauri::command]
pub async fn select_team(
    state: State<'_, Arc<StateManager>>,
    sm_state: State<'_, Arc<SaveManagerState>>,
    team_id: String,
    followed_region_ids: Option<Vec<String>>,
    followed_competition_ids: Option<Vec<String>>,
    on_progress: Channel<Progress>,
) -> Result<Game, String> {
    info!("[cmd] select_team: team_id={}", team_id);
    let mut sm = map_save_manager_lock_error(sm_state.0.lock())?;
    select_team_internal(
        &state,
        &mut sm,
        &team_id,
        CareerScope {
            regions: followed_region_ids,
            competitions: followed_competition_ids,
        },
        |_| Ok(()),
        shown_on(on_progress, "select_team"),
    )
    .map(|(game, _)| game)
}

/// Sends each step of the matches being played to the screen that called `command`. The screen may
/// have gone: a career is not lost for a message nobody reads.
fn shown_on(screen: Channel<Progress>, command: &'static str) -> impl FnMut(Progress) {
    move |progress| {
        if let Err(error) = screen.send(progress) {
            log::debug!("[cmd] {command}: progress not shown: {error}");
        }
    }
}

/// Takes the club, saves the career and installs it; returns the game as the screen must hold it,
/// and the id of its save.
///
/// Both callers hold the save manager before taking the operation lock, as saving does.
/// Check the snapshot in case the manager took a job while waiting for either lock.
pub(crate) fn select_team_internal(
    state: &StateManager,
    sm: &mut db::save_manager::SaveManager,
    team_id: &str,
    scope: CareerScope,
    check: impl FnOnce(&Game) -> Result<(), String>,
    mut on_progress: impl FnMut(Progress),
) -> Result<(Game, String), String> {
    let (mut game, loaded_save_id, operation) = crate::application::career::snapshot_career(state)?;
    check(&game)?;
    let current_stats_state = state
        .get_stats_state(|stats| stats.clone())
        .unwrap_or_default();
    // `game` is a copy of the active game, so a refusal leaves the session untouched.
    let stats_state = begin_career_with_progress(
        &mut game,
        team_id,
        scope,
        current_stats_state,
        &mut on_progress,
    )?;

    let save_id = persist_chosen_club(loaded_save_id.as_deref(), sm, &game, &stats_state)?;
    let shown = crate::application::career::install_career_for_screen(
        state,
        game,
        stats_state,
        Some(save_id.clone()),
        operation,
    );
    Ok((shown, save_id))
}

/// A save entry as the load-game list shows it: the indexed entry plus the
/// in-game time progress read from the save's own database. `None` dates mean
/// the save's database could not be read; the save still lists.
#[derive(Debug, Clone, serde::Serialize, TS)]
pub struct SaveEntryView {
    #[serde(flatten)]
    pub entry: SaveEntry,
    /// The day the career has reached.
    pub game_date: Option<String>,
    /// Whole days since the career started: 0 on its opening day.
    pub days_elapsed: Option<u32>,
}

#[tauri::command]
pub async fn get_saves(
    sm_state: State<'_, Arc<SaveManagerState>>,
) -> Result<Vec<SaveEntryView>, String> {
    log::debug!("[cmd] get_saves");
    let mut sm = map_save_manager_lock_error(sm_state.0.lock())?;
    get_saves_internal(&mut sm)
}

/// The save list behind `get_saves`, shared with its tests: every indexed save,
/// each with its in-game progress when the save's database is readable.
pub(crate) fn get_saves_internal(
    sm: &mut db::save_manager::SaveManager,
) -> Result<Vec<SaveEntryView>, String> {
    let saves = sm.load_saves()?;
    Ok(saves
        .into_iter()
        .map(|entry| {
            let progress = sm.save_progress(&entry.id);
            SaveEntryView {
                game_date: progress.as_ref().map(|p| p.game_date.clone()),
                days_elapsed: progress.map(|p| p.days_elapsed),
                // The screen needs the names, while only the index tracks the lookup.
                entry: SaveEntry {
                    names_known: false,
                    ..entry
                },
            }
        })
        .collect())
}

/// By default keep returning every pending name. The menu can also ask which were read
/// but could not be compared with the listed copy.
#[tauri::command]
pub async fn get_unread_save_files(
    sm_state: State<'_, Arc<SaveManagerState>>,
    only_uncompared: Option<bool>,
) -> Result<Vec<String>, String> {
    let sm = map_save_manager_lock_error(sm_state.0.lock())?;
    Ok(if only_uncompared == Some(true) {
        sm.uncompared_save_files()
    } else {
        sm.unread_save_files()
    })
}

/// How many bytes are kept of a career from before it was upgraded, or null when nothing is: what a
/// delete takes besides the career, for its confirmation to say (#1704).
#[tauri::command]
pub async fn get_bytes_kept_from_before_upgrades(
    sm_state: State<'_, Arc<SaveManagerState>>,
    save_id: String,
) -> Result<Option<u64>, String> {
    let sm = map_save_manager_lock_error(sm_state.0.lock())?;
    get_bytes_kept_from_before_upgrades_internal(&sm, &save_id)
}

pub(crate) fn get_bytes_kept_from_before_upgrades_internal(
    sm: &db::save_manager::SaveManager,
    save_id: &str,
) -> Result<Option<u64>, String> {
    sm.bytes_kept_from_before_upgrades(save_id)
}

#[tauri::command]
pub async fn delete_save(
    state: State<'_, Arc<StateManager>>,
    sm_state: State<'_, Arc<SaveManagerState>>,
    save_id: String,
) -> Result<bool, String> {
    info!("[cmd] delete_save: save_id={}", save_id);
    let mut sm = map_save_manager_lock_error(sm_state.0.lock())?;
    delete_save_internal(&state, &mut sm, &save_id)
}

/// `on_progress` hears of each day whose matches the save missed, as they are played, and nothing
/// when it missed none.
#[tauri::command]
pub async fn load_game(
    state: State<'_, Arc<StateManager>>,
    sm_state: State<'_, Arc<SaveManagerState>>,
    save_id: String,
    on_progress: Channel<Progress>,
) -> Result<String, String> {
    info!("[cmd] load_game: save_id={}", save_id);
    let mut sm = map_save_manager_lock_error(sm_state.0.lock())?;
    load_game_internal(&state, &mut sm, save_id, shown_on(on_progress, "load_game"))
}

/// Loads a save as the active career, and returns its manager's name.
pub(crate) fn load_game_internal(
    state: &StateManager,
    sm: &mut db::save_manager::SaveManager,
    save_id: String,
    mut on_progress: impl FnMut(Progress),
) -> Result<String, String> {
    let (mut game, stats_state) = sm.load_career_with_progress(&save_id, &mut on_progress)?;
    ofm_core::ai_hiring::seed_ai_managers(&mut game);
    ofm_core::season_context::refresh_game_context(&mut game);
    ofm_core::turn::settle_the_new_days_loans(&mut game);

    let mgr_name = format!("{} {}", game.manager.first_name, game.manager.last_name);

    // A loaded career must not inherit the previous career's transient session.
    crate::application::career::install_career(state, game, stats_state, Some(save_id));
    Ok(mgr_name)
}

/// Whether the active career still has to pick its first club, so the frontend only routes on the
/// answer and holds no copy of the rule.
#[tauri::command]
pub async fn get_career_stage(
    state: State<'_, Arc<StateManager>>,
) -> Result<ofm_core::career_stage::CareerStage, String> {
    get_career_stage_internal(&state)
}

/// The career stage of the active game, or the no-session error key when there is none.
pub fn get_career_stage_internal(
    state: &StateManager,
) -> Result<ofm_core::career_stage::CareerStage, String> {
    state
        .get_game(ofm_core::career_stage::career_stage)
        .ok_or("be.error.noActiveGameSession".to_string())
}

#[tauri::command]
pub async fn get_active_game(state: State<'_, Arc<StateManager>>) -> Result<Game, String> {
    log::debug!("[cmd] get_active_game");
    state
        .get_game(|g: &Game| g.clone())
        .ok_or("be.error.noActiveGameSession".to_string())
}

#[tauri::command]
pub async fn get_active_save_id(
    state: State<'_, Arc<StateManager>>,
) -> Result<Option<String>, String> {
    log::debug!("[cmd] get_active_save_id");
    Ok(state.get_save_id())
}

#[tauri::command]
pub async fn save_game(
    state: State<'_, Arc<StateManager>>,
    sm_state: State<'_, Arc<SaveManagerState>>,
    career_token: u64,
) -> Result<(), String> {
    info!("[cmd] save_game");
    let mut sm = map_save_manager_lock_error(sm_state.0.lock())?;
    persist_active_game(&state, &mut sm, Career::Token(career_token))
}

/// Save the current game and clear the active session so the player returns to the main menu.
#[tauri::command]
pub async fn exit_to_menu(
    state: State<'_, Arc<StateManager>>,
    sm_state: State<'_, Arc<SaveManagerState>>,
) -> Result<(), String> {
    info!("[cmd] exit_to_menu");
    let mut sm = map_save_manager_lock_error(sm_state.0.lock())?;
    crate::application::saving::exit_to_menu(&state, &mut sm)?;
    Ok(())
}

/// World-building fixtures shared by the tests of several clusters in this
/// module. Kept apart so each peel of `game.rs` can take its own tests with it
/// without duplicating a fixture or reaching into a sibling.
#[cfg(test)]
pub(crate) mod testkit;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod save_list_tests {
    /// Given a save whose names are recorded in the index
    /// When the list is sent to the screen
    /// Then the screen receives the names without the index flag.
    #[test]
    fn only_the_index_records_whether_names_are_known() {
        let dir = tempfile::tempdir().unwrap();
        let mut saves = db::save_manager::SaveManager::init(dir.path()).unwrap();
        saves
            .create_save(&super::testkit::make_bootstrap_test_game(), "Career A")
            .unwrap();

        let views = super::get_saves_internal(&mut saves).unwrap();
        let view = serde_json::to_value(&views[0]).unwrap();
        let index = serde_json::to_value(&saves.list_saves()[0]).unwrap();
        assert_eq!(index["names_known"], true);
        assert!(view.get("names_known").is_none());
        assert_eq!(view["manager_name"], index["manager_name"]);
        assert_eq!(view["team_name"], index["team_name"]);
    }
}

#[cfg(test)]
mod load_tests;

#[cfg(test)]
mod missed_match_tests;
