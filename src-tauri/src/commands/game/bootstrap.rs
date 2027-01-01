//! Persisting a new career, and the MCP auto-start that builds one from a file.
//!
//! The game rules for putting a manager in charge of a club live in
//! `ofm_core::career`; this is the part that touches saves and MCP.

use db::save_manager::SaveManager;
use domain::stats::StatsState;
#[cfg(feature = "mcp")]
use ofm_core::career::{begin_career, resume_career, CareerScope};
#[cfg(feature = "mcp")]
use ofm_core::career_stage::{career_stage, CareerStage};
use ofm_core::game::Game;

// Only `start_career_for_mcp` needs these, and it is behind the feature.
#[cfg(feature = "mcp")]
use {
    super::{
        build_game_from_imported_world_ranked, build_game_from_world_data, game_clock_for_world,
        load_world_data_from_path, manager_identity, map_save_manager_lock_error,
        normalize_startup_options, ManagerIdentity, RawStartupOptions, StartupOptions,
    },
    domain::manager::Manager,
    log::info,
    ofm_core::state::StateManager,
};

/// Persists a career that has just chosen its first club.
///
/// A career loaded from a save already has one, and the club goes into it; only a career that has
/// never been saved gets a new save. Creating one regardless would fork the loaded career: the
/// player continues in a second save and the one they loaded stays clubless.
///
/// `loaded_save_id` is the save id read together with `game` (see `snapshot_career`), never one
/// read later from the state: a load that lands in between would otherwise redirect this write
/// onto another career's save.
pub(crate) fn persist_chosen_club(
    loaded_save_id: Option<&str>,
    save_manager: &mut SaveManager,
    game: &Game,
    stats_state: &StatsState,
) -> Result<String, String> {
    if let Some(save_id) = loaded_save_id {
        save_manager.save_game_with_stats(game, stats_state, save_id)?;
        return Ok(save_id.to_string());
    }

    save_new_career(save_manager, game, stats_state)
}

/// Saves a career for the first time, under the name its manager is known by.
fn save_new_career(
    save_manager: &mut SaveManager,
    game: &Game,
    stats_state: &StatsState,
) -> Result<String, String> {
    let name = super::default_save_name(&game.manager.display_name);
    create_new_save(save_manager, game, stats_state, &name)
}

/// Deletes a save, and forgets it as the active one if it was: the career in memory would
/// otherwise keep writing to, and choosing a club would target, a save that no longer exists.
pub(crate) fn delete_save_internal(
    state: &ofm_core::state::StateManager,
    save_manager: &mut SaveManager,
    save_id: &str,
) -> Result<bool, String> {
    let deleted = save_manager.delete_save(save_id)?;
    if deleted && state.get_save_id().as_deref() == Some(save_id) {
        state.clear_save_id();
    }
    Ok(deleted)
}

pub(crate) fn create_new_save(
    save_manager: &mut SaveManager,
    game: &Game,
    stats_state: &StatsState,
    save_name: &str,
) -> Result<String, String> {
    save_manager.create_save_with_stats(game, stats_state, save_name)
}

#[cfg(feature = "mcp")]
pub const AUTO_START_NEEDS_CLUB_ERROR: &str = "--mcp-auto-start requires a team_id when the world's manager has never had a team. Format: \"world.json,team_id\" or \"random,team_id\" for a generated world (the same --mcp-seed gives the same team ids)";

/// What an MCP client may choose when it creates a career. Everything is optional,
/// and the defaults are the app's: this year, joining at the start of the season, twelve seasons of
/// history.
#[cfg(feature = "mcp")]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct McpCareerOptions {
    pub seed: Option<u64>,
    pub start_year: Option<i32>,
    pub start_phase: Option<String>,
    /// Seasons before the career. The last three are played, which takes a while; 0 skips them.
    pub history_depth_years: Option<u32>,
}

#[cfg(feature = "mcp")]
pub struct McpNewCareer<'a> {
    /// A world file to load; `None`, an empty string or `"random"` generates one.
    pub world_source: Option<&'a str>,
    pub team_id: Option<&'a str>,
    /// `None` leaves a snapshot's own manager as it is, or names a fresh one "Agent",
    /// "Manager" and "England".
    pub manager_first_name: Option<&'a str>,
    pub manager_last_name: Option<&'a str>,
    pub manager_nationality: Option<&'a str>,
    pub options: McpCareerOptions,
}

/// A career created for an MCP client: who manages it, and its save when it has one.
#[cfg(feature = "mcp")]
#[derive(Debug)]
pub struct McpCareerStarted {
    pub manager: ManagerIdentity,
    pub save_id: Option<String>,
}

/// Creates a manager and a world for an MCP client.
///
/// With a club (named, or already the world's manager's) the career begins and is
/// saved, and the save id comes back. So does one whose manager has had a club and is
/// out of work: they find the next by applying, and no later step would save it. A
/// manager who has never had one is installed clubless, as the app's first step leaves
/// them, and `game_select_team` finishes the job.
#[cfg(feature = "mcp")]
pub fn start_career_for_mcp(
    state_manager: &StateManager,
    save_manager_state: &crate::SaveManagerState,
    request: &McpNewCareer<'_>,
) -> Result<McpCareerStarted, String> {
    let named = manager_identity(
        request.manager_first_name.unwrap_or("Agent"),
        request.manager_last_name.unwrap_or("Manager"),
        request.manager_nationality.unwrap_or("England"),
    )?;
    let startup_options = normalize_startup_options(Some(RawStartupOptions::new(
        request.options.start_year,
        request.options.start_phase.clone(),
        request.options.history_depth_years,
    )))?;
    let mut world = load_world_for_mcp(
        request.world_source,
        request.options.seed,
        startup_options.start_year,
    )?;

    let manager = take_or_create_manager(&mut world, request, named, &startup_options)?;
    let identity = ManagerIdentity {
        first_name: manager.first_name.clone(),
        last_name: manager.last_name.clone(),
        nationality: manager.nationality.clone(),
    };
    let clock = game_clock_for_world(&startup_options, &world.metadata)?;
    // A world file is made ready for a career as it is built, by the one preparation `ofm_core`
    // owns; a generated world is built as it is.
    let (mut game, current_stats_state) = if is_world_file(request.world_source) {
        build_game_from_imported_world_ranked(
            clock,
            manager,
            &startup_options,
            world,
            ofm_core::generator::ReputationBasis::Stored,
            &mut |_| {},
        )
    } else {
        build_game_from_world_data(clock, manager, &startup_options, world)
    };

    info!(
        "[mcp-bootstrap] Built game: {} teams, {} players, manager.team_id={:?}",
        game.teams.len(),
        game.players.len(),
        game.manager.team_id,
    );

    // A manager who already has a career in this world is resuming it, so the clock
    // stays where the world put it. Otherwise a club is being chosen, which is
    // `begin_career`'s job, and it dates contracts itself after placing the clock.
    let resumes = match career_stage(&game) {
        CareerStage::Employed => true,
        CareerStage::Unemployed => request.team_id.is_none(),
        CareerStage::AwaitingClub => false,
    };
    let stats_state = if resumes {
        resume_career(&mut game, current_stats_state)
    } else if let Some(team_id) = request.team_id {
        begin_career(
            &mut game,
            team_id,
            CareerScope::default(),
            current_stats_state,
        )?
    } else {
        crate::application::career::install_career(state_manager, game, current_stats_state, None);
        return Ok(McpCareerStarted {
            manager: identity,
            save_id: None,
        });
    };

    let mut sm = map_save_manager_lock_error(save_manager_state.0.lock())?;
    let save_id = save_new_career(&mut sm, &game, &stats_state)?;

    crate::application::career::install_career(
        state_manager,
        game,
        stats_state,
        Some(save_id.clone()),
    );
    info!("[mcp-bootstrap] Game saved with ID: {}", save_id);
    Ok(McpCareerStarted {
        manager: identity,
        save_id: Some(save_id),
    })
}

#[cfg(feature = "mcp")]
fn is_world_file(world_source: Option<&str>) -> bool {
    !matches!(world_source, None | Some("") | Some("random"))
}

#[cfg(feature = "mcp")]
fn load_world_for_mcp(
    world_source: Option<&str>,
    seed: Option<u64>,
    start_year: i32,
) -> Result<ofm_core::generator::WorldData, String> {
    if !is_world_file(world_source) {
        let seed = seed.unwrap_or_else(ofm_core::seed::fresh_seed);
        let mut config = ofm_core::generator::WorldGenConfig::compact();
        config.opening_year = u32::try_from(start_year).ok();
        return Ok(ofm_core::generator::generate_world_data_seeded_with(
            seed,
            &config,
            &ofm_core::generator::DefinitionSources::embedded_only(),
        ));
    }
    let mut world = load_world_data_from_path(world_source.unwrap_or_default())?;
    if seed.is_some() {
        world.generation_seed = seed;
    }
    Ok(world)
}

/// A snapshot's own `mgr_user` keeps its club and history; anything else gets a
/// fresh 45-year-old manager.
#[cfg(feature = "mcp")]
fn take_or_create_manager(
    world: &mut ofm_core::generator::WorldData,
    request: &McpNewCareer<'_>,
    named: ManagerIdentity,
    startup_options: &StartupOptions,
) -> Result<Manager, String> {
    if let Some(idx) = world.managers.iter().position(|m| m.id == "mgr_user") {
        let mut existing = world.managers.remove(idx);
        // An absent name stays absent: the world's own manager then keeps theirs.
        if request.manager_first_name.is_some() {
            existing.first_name = named.first_name;
        }
        if request.manager_last_name.is_some() {
            existing.last_name = named.last_name;
        }
        // The name the caller gives is what the manager is called, so the one the snapshot knew
        // them by goes with the name it stood for.
        if request.manager_first_name.is_some() || request.manager_last_name.is_some() {
            existing.set_known_as(None);
        }
        if request.manager_nationality.is_some() {
            existing.nationality = named.nationality;
        }
        return Ok(existing);
    }
    let reference_date = game_clock_for_world(startup_options, &world.metadata)?
        .current_date
        .date_naive();
    let dob = reference_date - chrono::Duration::days(45 * 365);
    Ok(Manager::new(
        "mgr_user".to_string(),
        named.first_name,
        named.last_name,
        dob.format("%Y-%m-%d").to_string(),
        named.nationality,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::game::testkit::{make_bootstrap_test_game, sample_stats_state};

    #[test]
    fn create_new_save_persists_stats_state_on_first_save() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let saves_dir = std::env::temp_dir().join(format!("ofm-game-command-tests-{}", unique));
        std::fs::create_dir_all(&saves_dir).unwrap();
        let mut save_manager = SaveManager::init(&saves_dir).unwrap();
        let game = make_bootstrap_test_game();
        let stats_state = sample_stats_state();

        let save_id =
            create_new_save(&mut save_manager, &game, &stats_state, "Stats Career").unwrap();
        let loaded_stats = save_manager.load_stats_state(&save_id).unwrap();

        assert_eq!(loaded_stats.team_matches().len(), 1);
        assert_eq!(loaded_stats.player_matches().len(), 1);
        assert_eq!(loaded_stats.team_matches().next().unwrap().team_id, "team1");

        std::fs::remove_dir_all(&saves_dir).unwrap();
    }

    /// Given a clubless career loaded from a save
    /// When the player picks a club
    /// Then the loaded save is updated in place: same id, now with the club, and no second save.
    #[test]
    fn choosing_a_club_in_a_loaded_career_updates_its_own_save() {
        let dir = tempfile::tempdir().unwrap();
        let mut save_manager = SaveManager::init(dir.path()).unwrap();
        let state = ofm_core::state::StateManager::new();
        let mut game = make_bootstrap_test_game();
        game.manager.team_id = None;
        let loaded_id =
            create_new_save(&mut save_manager, &game, &sample_stats_state(), "Loaded").unwrap();
        state.set_save_id(loaded_id.clone());

        game.manager.team_id = Some("team1".to_string());
        let saved_id = persist_chosen_club(
            state.get_save_id().as_deref(),
            &mut save_manager,
            &game,
            &sample_stats_state(),
        )
        .unwrap();

        assert_eq!(saved_id, loaded_id);
        assert_eq!(save_manager.load_saves().unwrap().len(), 1);
        assert_eq!(
            save_manager.load_game(&loaded_id).unwrap().manager.team_id,
            Some("team1".to_string())
        );
    }

    /// Given a career that has never been saved
    /// When the player picks a club
    /// Then a new save is created and its id returned.
    #[test]
    fn choosing_a_club_in_a_never_saved_career_creates_a_save() {
        let dir = tempfile::tempdir().unwrap();
        let mut save_manager = SaveManager::init(dir.path()).unwrap();
        let state = ofm_core::state::StateManager::new();
        let mut game = make_bootstrap_test_game();
        game.manager.team_id = Some("team1".to_string());

        let saved_id = persist_chosen_club(
            state.get_save_id().as_deref(),
            &mut save_manager,
            &game,
            &sample_stats_state(),
        )
        .unwrap();

        assert_eq!(save_manager.load_saves().unwrap().len(), 1);
        assert_eq!(save_manager.load_saves().unwrap()[0].id, saved_id);
        // Read back through a fresh connection to the .db, not just the index.
        assert_eq!(
            save_manager.load_game(&saved_id).unwrap().manager.team_id,
            Some("team1".to_string())
        );
    }

    /// Given a career that has never been saved, whose manager is known as Gaffer
    /// When the player picks a club
    /// Then the new save is named after Gaffer
    #[test]
    fn a_new_save_is_named_after_the_manager_as_they_are_known() {
        let dir = tempfile::tempdir().unwrap();
        let mut save_manager = SaveManager::init(dir.path()).unwrap();
        let mut game = make_bootstrap_test_game();
        game.manager.set_known_as(Some("Gaffer".to_string()));

        persist_chosen_club(None, &mut save_manager, &game, &sample_stats_state()).unwrap();

        assert_eq!(
            save_manager.load_saves().unwrap()[0].name,
            "be.save.defaultName?manager=Gaffer"
        );
    }

    /// Given an active career whose save is deleted from the menu
    /// When the active save id is read afterwards
    /// Then it is cleared, so choosing a club cannot target a deleted save.
    #[test]
    fn deleting_the_active_save_clears_the_active_save_id() {
        let dir = tempfile::tempdir().unwrap();
        let mut save_manager = SaveManager::init(dir.path()).unwrap();
        let state = ofm_core::state::StateManager::new();
        let game = make_bootstrap_test_game();
        let active_id =
            create_new_save(&mut save_manager, &game, &sample_stats_state(), "Active").unwrap();
        state.set_save_id(active_id.clone());

        let deleted = delete_save_internal(&state, &mut save_manager, &active_id).unwrap();

        assert!(deleted);
        assert_eq!(state.get_save_id(), None);
    }

    /// Given an active career and a different save
    /// When the other save is deleted
    /// Then the active save id is untouched.
    #[test]
    fn deleting_another_save_keeps_the_active_save_id() {
        let dir = tempfile::tempdir().unwrap();
        let mut save_manager = SaveManager::init(dir.path()).unwrap();
        let state = ofm_core::state::StateManager::new();
        let game = make_bootstrap_test_game();
        let active_id =
            create_new_save(&mut save_manager, &game, &sample_stats_state(), "Active").unwrap();
        let other_id =
            create_new_save(&mut save_manager, &game, &sample_stats_state(), "Other").unwrap();
        state.set_save_id(active_id.clone());

        delete_save_internal(&state, &mut save_manager, &other_id).unwrap();

        assert_eq!(state.get_save_id(), Some(active_id));
    }
}

#[cfg(all(test, feature = "mcp"))]
mod mcp_career_tests {
    use super::*;
    use crate::commands::game::testkit::{
        assert_every_match_was_played_and_saved, at_noon, league_of_two_matches,
        make_historical_snapshot_world, statistics_in_save,
    };
    use ofm_core::career::{start_phase_for_game, StartPhase};

    struct Sandbox {
        state: StateManager,
        saves: crate::SaveManagerState,
        dir: tempfile::TempDir,
    }

    fn sandbox() -> Sandbox {
        let dir = tempfile::tempdir().unwrap();
        let saves = crate::SaveManagerState(std::sync::Mutex::new(
            SaveManager::init(dir.path()).unwrap(),
        ));
        Sandbox {
            state: StateManager::new(),
            saves,
            dir,
        }
    }

    fn start(
        sandbox: &Sandbox,
        team_id: Option<&str>,
        options: McpCareerOptions,
    ) -> Result<Option<String>, String> {
        start_career_for_mcp(
            &sandbox.state,
            &sandbox.saves,
            &McpNewCareer {
                world_source: None,
                team_id,
                manager_first_name: Some("Ada"),
                manager_last_name: Some("Lovelace"),
                manager_nationality: Some("England"),
                options,
            },
        )
        .map(|career| career.save_id)
    }

    /// Given the auto-start flags' path, which reaches the career without a tool
    /// When it names a manager in 31 letters
    /// Then it is refused by the rule the create-manager screen has, and no career opens
    #[test]
    fn a_career_is_not_opened_for_a_name_the_screen_refuses() {
        let sandbox = sandbox();
        let long = "a".repeat(31);
        let request = McpNewCareer {
            manager_first_name: Some(&long),
            ..named(None, None, None)
        };

        let refused = start_career_for_mcp(&sandbox.state, &sandbox.saves, &request);

        assert_eq!(refused.unwrap_err(), "be.error.createManager.nameMaxLength");
        assert!(sandbox.state.get_game(|_| ()).is_none());
    }

    fn seeded(seed: u64) -> McpCareerOptions {
        McpCareerOptions {
            seed: Some(seed),
            history_depth_years: Some(0),
            ..Default::default()
        }
    }

    /// Given a seeded MCP start in 1962, when the world is installed, then its players belong to 1962.
    #[test]
    fn an_mcp_career_dates_the_squads_for_its_start_year() {
        let sandbox = sandbox();
        start(
            &sandbox,
            None,
            McpCareerOptions {
                start_year: Some(1962),
                ..seeded(7)
            },
        )
        .unwrap();

        sandbox
            .state
            .get_game(|game| {
                assert!(!game.players.is_empty());
                assert!(
                    game.players
                        .iter()
                        .all(|p| (1927..=1945)
                            .contains(&p.date_of_birth[..4].parse::<i32>().unwrap()))
                );
            })
            .unwrap();
    }

    type Identities = (Vec<String>, Vec<String>, Vec<String>, Vec<String>);

    fn identities(sandbox: &Sandbox) -> Identities {
        sandbox
            .state
            .get_game(|game| {
                (
                    game.teams.iter().map(|t| t.id.clone()).collect(),
                    game.players.iter().map(|p| p.id.clone()).collect(),
                    game.competitions.iter().map(|c| c.id.clone()).collect(),
                    game.competitions
                        .iter()
                        .flat_map(|c| &c.fixtures)
                        .map(|f| format!("{} {} {}", f.date, f.home_team_id, f.away_team_id))
                        .collect(),
                )
            })
            .unwrap()
    }

    /// Given a sandbox with no game and no world file
    /// When a career is created from a seed with no club
    /// Then a generated world is installed, clubless, and nothing is saved.
    #[test]
    fn a_generated_world_needs_no_world_source() {
        let sandbox = sandbox();

        let save_id = start(&sandbox, None, seeded(7)).unwrap();

        assert_eq!(save_id, None);
        let (club, teams) = sandbox
            .state
            .get_game(|game| (game.manager.team_id.clone(), game.teams.len()))
            .unwrap();
        assert_eq!(club, None);
        assert!(teams > 0);
        assert_eq!(sandbox.state.get_save_id(), None);
    }

    /// Given two sandboxes
    /// When both generate from one seed, and a third from another
    /// Then team, player and competition ids agree for the first two and differ for the third.
    #[test]
    fn the_same_seed_gives_the_same_core() {
        let (one, two, other) = (sandbox(), sandbox(), sandbox());
        start(&one, None, seeded(7)).unwrap();
        start(&two, None, seeded(7)).unwrap();
        start(&other, None, seeded(8)).unwrap();

        assert!(
            !identities(&one).3.is_empty(),
            "the world has fixtures to compare"
        );
        assert_eq!(identities(&one), identities(&two));
        assert_ne!(identities(&one).0, identities(&other).0);
        assert_eq!(one.state.get_game(|g| g.seed), Some(7));
    }

    /// Given a generated world and a club chosen from it
    /// When the career starts at seasonStart and at midSeason in 2030
    /// Then each opens in 2030 in its own phase, and is saved.
    #[test]
    fn the_start_options_reach_the_career() {
        let probe = sandbox();
        start(&probe, None, seeded(7)).unwrap();
        let club = probe.state.get_game(|g| g.teams[0].id.clone()).unwrap();

        for (phase, expected) in [
            ("seasonStart", StartPhase::SeasonStart),
            ("midSeason", StartPhase::MidSeason),
        ] {
            let sandbox = sandbox();
            let options = McpCareerOptions {
                seed: Some(7),
                start_year: Some(2030),
                start_phase: Some(phase.to_string()),
                history_depth_years: Some(0),
            };

            let save_id = start(&sandbox, Some(&club), options).unwrap();

            assert!(save_id.is_some());
            let (year, started) = sandbox
                .state
                .get_game(|g| {
                    (
                        chrono::Datelike::year(&g.clock.current_date),
                        start_phase_for_game(g),
                    )
                })
                .unwrap();
            assert_eq!((year, started), (2030, expected));
        }
    }

    /// Given no career
    /// When an agent asks for one with more history than the app offers
    /// Then it is refused.
    #[test]
    fn more_history_than_the_app_offers_is_refused() {
        let sandbox = sandbox();
        let too_deep = McpCareerOptions {
            history_depth_years: Some(25),
            ..seeded(7)
        };
        assert_eq!(
            start(&sandbox, None, too_deep).unwrap_err(),
            "be.error.createManager.historyDepthMax"
        );
    }

    /// Given no career
    /// When an agent asks for one with no history
    /// Then no club of its world has a past.
    #[test]
    fn a_world_without_history_has_no_past() {
        let sandbox = sandbox();

        start(&sandbox, None, seeded(7)).unwrap();

        let has_a_past = sandbox
            .state
            .get_game(|game| game.teams.iter().any(|team| !team.history.is_empty()));
        assert_eq!(has_a_past, Some(false));
    }

    /// Given no career
    /// When creation is asked for an invalid phase
    /// Then it is refused, no game is installed, and a valid creation then succeeds.
    #[test]
    fn an_invalid_phase_is_refused() {
        let sandbox = sandbox();
        let bad = McpCareerOptions {
            start_phase: Some("nextWeek".to_string()),
            ..seeded(7)
        };

        let refused = start(&sandbox, None, bad);

        assert_eq!(
            refused.unwrap_err(),
            "be.error.createManager.invalidStartPhase"
        );
        assert!(sandbox.state.get_game(|_| ()).is_none());
        assert!(start(&sandbox, None, seeded(7)).is_ok());
    }

    /// Given a club that is not in the generated world
    /// When the career is created for it
    /// Then it is refused and nothing is installed or saved.
    #[test]
    fn an_unknown_club_installs_nothing() {
        let sandbox = sandbox();

        let refused = start(&sandbox, Some("no_such_team"), seeded(7));

        assert_eq!(refused.unwrap_err(), "be.error.teamNotFound");
        assert!(sandbox.state.get_game(|_| ()).is_none());
        assert_eq!(sandbox.state.get_save_id(), None);
    }

    fn world_with_a_snapshot_manager() -> ofm_core::generator::WorldData {
        let mut world = ofm_core::generator::WorldData::default();
        world.managers.push(Manager::new(
            "mgr_user".to_string(),
            "Grace".to_string(),
            "Hopper".to_string(),
            "1980-01-01".to_string(),
            "Scotland".to_string(),
        ));
        world
    }

    fn named(
        first: Option<&'static str>,
        last: Option<&'static str>,
        nationality: Option<&'static str>,
    ) -> McpNewCareer<'static> {
        McpNewCareer {
            world_source: None,
            team_id: None,
            manager_first_name: first,
            manager_last_name: last,
            manager_nationality: nationality,
            options: McpCareerOptions::default(),
        }
    }

    fn the_default_identity() -> ManagerIdentity {
        manager_identity("Agent", "Manager", "England").expect("the defaults are valid")
    }

    /// Given a snapshot whose manager is "Grace Hopper" of Scotland
    /// When the caller explicitly names "Agent", "Manager" and "England"
    /// Then those names are used, because only an absent name keeps the snapshot's.
    #[test]
    fn an_explicit_name_equal_to_the_default_still_overrides() {
        let startup = normalize_startup_options(None).unwrap();
        let mut world = world_with_a_snapshot_manager();

        let manager = take_or_create_manager(
            &mut world,
            &named(Some("Agent"), Some("Manager"), Some("England")),
            the_default_identity(),
            &startup,
        )
        .unwrap();

        assert_eq!(
            (manager.first_name, manager.last_name, manager.nationality),
            (
                "Agent".to_string(),
                "Manager".to_string(),
                "England".to_string()
            )
        );
    }

    /// Given a snapshot whose manager Grace Hopper is known as Amazing Grace
    /// When the caller names the manager Ada Lovelace
    /// Then the manager is called Ada Lovelace everywhere, and by the old name nowhere
    #[test]
    fn a_renamed_snapshot_manager_is_called_by_the_new_name() {
        let startup = normalize_startup_options(None).unwrap();
        let mut world = world_with_a_snapshot_manager();
        world.managers[0].set_known_as(Some("Amazing Grace".to_string()));

        let manager = take_or_create_manager(
            &mut world,
            &named(Some("Ada"), Some("Lovelace"), None),
            manager_identity("Ada", "Lovelace", "England").unwrap(),
            &startup,
        )
        .unwrap();

        assert_eq!(manager.known_as, None);
        assert_eq!(manager.display_name, "Ada Lovelace");
    }

    /// Given a snapshot manager and a caller who names nobody
    /// When the manager is taken
    /// Then the snapshot's manager is kept as it was.
    #[test]
    fn an_absent_name_keeps_the_snapshots_manager() {
        let startup = normalize_startup_options(None).unwrap();
        let mut world = world_with_a_snapshot_manager();

        let manager = take_or_create_manager(
            &mut world,
            &named(None, None, None),
            the_default_identity(),
            &startup,
        )
        .unwrap();

        assert_eq!(manager.first_name, "Grace");
        assert_eq!(manager.nationality, "Scotland");
    }

    /// Given a snapshot of 20 November whose manager has a club, and whose league's two matches of
    ///       earlier that month were never played
    /// When a client auto-starts from it, which chooses no club
    /// Then both matches were played, and their statistics are in the save's file
    #[test]
    fn a_resumed_snapshot_plays_the_matches_it_left_unplayed() {
        let sandbox = sandbox();
        let mut world = make_historical_snapshot_world();
        world.league = Some(league_of_two_matches(at_noon(2031, 11, 1)));
        let mut manager = world_with_a_snapshot_manager().managers.remove(0);
        manager.hire("team2".to_string());
        world.teams[1].manager_id = Some(manager.id.clone());
        world.managers.push(manager);
        let world_file = sandbox.dir.path().join("snapshot-world.json");
        std::fs::write(&world_file, serde_json::to_string(&world).unwrap()).unwrap();

        let started = start_career_for_mcp(
            &sandbox.state,
            &sandbox.saves,
            &McpNewCareer {
                world_source: world_file.to_str(),
                ..named(None, None, None)
            },
        )
        .unwrap();

        let game = sandbox.state.get_game(Clone::clone).unwrap();
        assert_eq!(game.manager.team_id.as_deref(), Some("team2"));
        let save_id = started.save_id.expect("the career is saved");
        let saved = statistics_in_save(sandbox.dir.path(), &save_id);
        assert_every_match_was_played_and_saved(&game, &saved);
    }

    #[test]
    fn the_auto_start_error_explains_the_generated_form() {
        assert!(AUTO_START_NEEDS_CLUB_ERROR.contains("random,team_id"));
    }
}
