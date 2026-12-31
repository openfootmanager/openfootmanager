mod application;
mod atomic_file;
mod build_info;
mod commands;
mod crash;
mod main_window;
mod platform;
mod release_channel;
mod report;
mod single_instance;
mod updater;
// Only the Linux tests change the environment (the session bus address, the graphics profile).
#[cfg(test)]
mod release_workflows;
#[cfg(all(test, target_os = "linux"))]
mod test_env;
#[cfg(test)]
mod workflow_yaml;
pub use application::channel_switch::{ChannelSwitchPlan, SwitchOutcome, SwitchRoute};
pub use application::updates::{UpdateOffer, UpdateRoute};
pub use commands::channel_save_copy::ChannelSaveCopyOffer;
pub use commands::channel_save_delete::{CareersPlayedOnThere, DeleteHereOutcome};
pub use commands::contracts::FreeAgentOpeningOfferCommandResponse;
pub use commands::finances::EnvelopeReallocationCommandResponse;
pub use commands::jobs::JobApplicationResponse;
pub use commands::package_editor::PackageProjectData;
pub use commands::settings::{ClearSavesReport, KeptCareer};
pub use commands::world_library::{WorldLibraryRow, WorldsLibrary};
use commands::*;
pub use crash::CrashNotice;
pub use release_channel::ReleaseChannel;

#[cfg(feature = "mcp")]
mod mcp_server;

use commands::channel_save_copy::DataFolders;
use db::legacy_migration::LegacyMigrationResult;
use db::save_manager::SaveManager;
use ofm_core::state::StateManager;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub(crate) use db::save_manager::SAVE_MANAGER_UNAVAILABLE_ERROR;

/// Tauri-managed wrapper around SaveManager.
pub struct SaveManagerState(pub Mutex<SaveManager>);

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Before anything that needs a display or a file: a harness asks a binary what it was built
    // from without starting it, so a stale build is refused whatever the display is doing.
    if build_info::requested(std::env::args_os().skip(1)) {
        println!("{}", build_info::build_version());
        return;
    }

    // First of all, so that everything below is covered — including plugin registration and the
    // graphics configuration, where a panic would otherwise leave nothing at all behind. The hook
    // has no file to write to yet; `setup` gives it one as soon as the app data directory
    // resolves. See `crash`.
    crash::install_panic_hook();

    // Must run before the webview is built: on Linux, WebKitGTK and the graphics driver read the
    // variables this sets when the web process starts. A no-op on Windows and macOS.
    // See `platform` and `docs/LINUX_GRAPHICS.md`.
    platform::configure_graphics(main_window::headless_requested());

    let state_manager = Arc::new(StateManager::new());

    // The single-instance guard goes first, as the plugin requires: a second launch has to be
    // seen, and handed to the running window, before anything else starts. The graphics startup
    // attempt is recorded right after it, so a second launch records nothing. See
    // `single_instance::guarded_builder`.
    let result = single_instance::guarded_builder(tauri::Builder::default())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        // Registered with no permission for the webview: checks go through Rust, behind the
        // online-features gate (`updater`).
        .plugin(updater::plugin())
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log::LevelFilter::Info)
                .level_for("openfootmanager_lib", log::LevelFilter::Debug)
                .level_for("ofm_core", log::LevelFilter::Debug)
                .level_for("engine", log::LevelFilter::Debug)
                .level_for("db", log::LevelFilter::Debug)
                // `KeepAll` meant the log folder grew for the life of the install and was never
                // pruned — on a machine that had played a few hundred hours, the folder a bug
                // reporter is asked to zip up is the largest thing in the report and almost all of
                // it predates the bug. Five rotations of 5 MB bounds it at ~25 MB while still
                // covering several sessions back. `KeepSome(5)` is five archived files plus
                // the one currently being written, so the real ceiling is ~30 MB.
                .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepSome(5))
                .max_file_size(5_000_000) // 5 MB per log file
                .build(),
        )
        .manage(state_manager.clone())
        .manage(Arc::new(report::prepared::PreparedUploads::default()))
        .manage(Arc::new(commands::report::PreviewedReport::default()))
        .manage(updater::LaunchUpdate::default())
        .setup(move |app| {
            use tauri::Manager as TauriManager;

            main_window::show_unless_headless(app)?;
            platform::watch_web_processes(app);

            let app_data_dir = prepare_data_dir(app.path().app_data_dir())?;

            // Give the panic hook somewhere to write, then report and clear whatever the previous
            // launch left. Done here rather than later in `setup` so that a panic in any of the
            // startup work below — save manager init, the legacy migration — is itself recorded.
            crash::set_crash_file(crash::crash_file_in(&app_data_dir));
            // Held rather than dropped: the file has to be cleared here or the same crash is
            // reported on every launch, but the bug report is filed later in this same session.
            app.manage(crash::PreviousCrash(crash::take_previous_crash(
                &app_data_dir,
            )));
            app.manage(crash::CrashPromptDismissed::default());

            if let Ok(cache_dir) = app.path().app_cache_dir() {
                report::prepared::sweep_stale_uploads(&cache_dir);
            }

            let mut save_manager =
                open_save_manager(&app_data_dir, || DataFolders::of(app.handle()))?;

            // Run legacy migration if old saves.db exists
            if db::legacy_migration::has_legacy_db(&app_data_dir) {
                log::info!("[setup] Legacy saves.db detected, migrating...");
                match db::legacy_migration::migrate_legacy_saves(&app_data_dir, &mut save_manager) {
                    Ok(results) => {
                        let (success, failed) = migration_counts(&results);
                        log::info!(
                            "[setup] Legacy migration complete: {} succeeded, {} failed",
                            success,
                            failed
                        );
                    }
                    Err(e) => log::error!("[setup] Legacy migration failed: {}", e),
                }
            }

            app.manage(Arc::new(SaveManagerState(Mutex::new(save_manager))));

            #[cfg(feature = "mcp")]
            start_from_config(
                mcp_server::config::parse_mcp_config_from_args(),
                |mcp_config| {
                    use tauri::Emitter;

                    let state = app.state::<Arc<StateManager>>().inner().clone();
                    let saves = app.state::<Arc<SaveManagerState>>().inner().clone();
                    let app_handle = app.handle().clone();

                    if let Some(request) = auto_start_request(&mcp_config) {
                        let started =
                            commands::game::start_career_for_mcp(&state, &saves, &request);
                        let save_id = auto_start_save_id(started.map(|career| career.save_id))?;
                        log::info!("[mcp] Bootstrap complete, save_id={}", save_id);
                        // The career is already saved, so a missed window event must not stop the server.
                        let _ = app_handle.emit("game-state-changed", ());
                    }

                    let mcp_port = mcp_config.port;
                    tauri::async_runtime::spawn(async move {
                        if let Err(e) =
                            mcp_server::start_mcp_server(mcp_config, state, saves, app_handle).await
                        {
                            log::error!("[mcp] MCP server failed: {}", e);
                        }
                    });

                    log::info!("[mcp] Starting MCP server on port {}", mcp_port);
                    Ok(())
                },
            )?;

            // Last, deliberately: everything above can abort startup for reasons that have
            // nothing to do with rendering — an unreadable save directory, a failed migration, a
            // bad MCP config. Clearing the graphics marker only once past all of them keeps those
            // failures from being counted as evidence that the GPU path is broken and eventually
            // dropping the player onto CPU compositing for a save-system fault.
            platform::watch_startup();

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_world_databases,
            install_package,
            list_installed_packages,
            uninstall_package,
            check_package_stack,
            get_nations,
            start_new_game,
            validate_competition_definitions,
            validate_manager_dob,
            validate_world_package,
            inspect_world_package,
            export_world_database,
            write_temp_database,
            select_team,
            get_saves,
            get_unread_save_files,
            get_bytes_kept_from_before_upgrades,
            load_game,
            get_active_game,
            get_career_stage,
            get_players_page,
            get_teams_directory,
            get_team_card,
            get_team_selection_ratings,
            get_schedule,
            get_match_report,
            get_news_feed,
            get_messages_page,
            get_competitions_view,
            get_session_state,
            get_club_league_standing,
            get_scouted_report,
            get_player_knowledge,
            get_visible_wage,
            get_potential_opinion,
            get_player_career,
            get_youth_prospect_opinions,
            get_youth_prospect_values,
            get_position_ratings,
            get_familiarity,
            get_tactics_lineup,
            get_manager_standing,
            get_board_expectation,
            get_job_board_preview,
            get_career_start_board_preview,
            get_managers_page,
            get_squad,
            get_staff,
            get_active_save_id,
            advance_time,
            advance_time_with_mode,
            upgrade_facility,
            get_finance_snapshot,
            request_board_support,
            reallocate_board_envelopes,
            request_marketing_campaign,
            request_sponsor_pitch,
            propose_renewal,
            delegate_renewals,
            preview_renewal_financial_impact,
            offer_free_agent_contract,
            preview_free_agent_contract_impact,
            get_free_agent_opening_offer,
            set_contract_exit_intent,
            clear_contract_exit_intent,
            preview_contract_termination,
            get_contract_warning_stages,
            terminate_contract_now,
            set_formation,
            set_slot_position,
            list_custom_tactics,
            get_custom_tactic_differences,
            save_custom_tactic,
            save_current_tactic,
            apply_custom_tactic,
            rename_custom_tactic,
            delete_custom_tactic,
            legacy_tactics_import_pending,
            mark_legacy_tactics_imported,
            set_starting_xi,
            set_play_style,
            apply_tactic_preset,
            get_tactics_blueprint_status,
            set_team_match_roles,
            set_training,
            get_squad_fitness,
            get_position_groups,
            set_training_schedule,
            get_training_focus_attributes,
            get_rating_tiers,
            get_condition_bands,
            get_morale_bands,
            set_training_groups,
            set_player_training_focus,
            set_player_squad_role,
            set_player_role,
            set_tactics_phase,
            assign_jersey_number,
            set_team_kit_pattern,
            hire_staff,
            release_staff,
            mark_message_read,
            get_archived_messages,
            delete_message,
            delete_messages,
            mark_all_messages_read,
            clear_old_messages,
            save_game,
            auto_select_set_pieces,
            toggle_transfer_list,
            toggle_loan_list,
            make_transfer_bid,
            make_loan_offer,
            exercise_loan_buy_option,
            preview_transfer_bid_financial_impact,
            get_bid_negotiation_status,
            get_resumed_transfer_feedback,
            respond_to_offer,
            respond_to_loan_offer,
            counter_loan_offer,
            counter_offer,
            send_scout,
            start_youth_scouting,
            cancel_youth_scouting,
            reassign_youth_scouting,
            check_season_complete,
            advance_to_next_season,
            get_season_awards,
            get_league_season_awards,
            get_followed_division,
            get_hall_of_fame_legends,
            get_hall_of_fame_champions,
            get_retired_player,
            resolve_message_action,
            start_live_match,
            get_player_match_history,
            get_player_stats_overview,
            get_team_match_history,
            get_team_stats_overview,
            step_live_match,
            apply_match_command,
            get_match_snapshot,
            get_live_player_status,
            get_live_match_user_side,
            get_roles_after_substitutions,
            finish_live_match,
            generate_player_portrait,
            prewarm_player_portraits,
            delete_save,
            skip_to_match_day,
            advance_to_next_event,
            advance_one_day,
            check_blocking_actions,
            apply_team_talk,
            submit_press_conference,
            exit_to_menu,
            get_settings,
            save_settings,
            clear_all_saves,
            get_available_jobs,
            apply_for_job,
            get_manager_profiles,
            save_manager_profile,
            update_manager_profile,
            delete_manager_profile,
            touch_manager_profile,
            run_sim_batch,
            run_single_seeded_match,
            create_package_project,
            create_world_project,
            suggest_package_id,
            preview_participant_count,
            default_archive_name,
            read_package_project,
            get_worlds_library,
            validate_package_project,
            save_package_project,
            build_ofm,
            extract_ofm_for_editing,
            copy_package_asset,
            export_teams_csv,
            export_players_csv,
            read_file_as_data_url,
            commands::report::collect_diagnostics,
            commands::report::export_report_bundle,
            commands::report::discard_prepared_report,
            commands::report::redact_report_fields,
            commands::report::suggested_report_file_name,
            commands::report::report_upload_available,
            commands::report::upload_report_bundle,
            commands::report::list_submitted_reports,
            commands::report::crash_notice,
            commands::report::dismiss_crash_notice,
            commands::channel_save_copy::channel_save_copy_offer,
            commands::channel_save_copy::answer_channel_save_copy_offer,
            commands::channel_save_copy::channel_save_copy_plan,
            commands::channel_save_copy::copy_other_channel_saves,
            commands::channel_save_delete::careers_played_on_there,
            commands::channel_save_delete::delete_career_played_on_there,
            commands::updates::check_for_update,
            commands::updates::install_update,
            commands::updates::dismiss_update,
            commands::updates::channel_switch_plan,
            commands::updates::switch_channel
        ])
        .run(tauri::generate_context!());

    if let Err(error) = result {
        // `panic_any(error)` used to be the whole of this. It carried a `tauri::Error`, which no
        // panic handler can print — so the one failure that guarantees the player sees nothing at
        // all was also the one that told us least. Panicking with the formatted message puts the
        // reason in the log file, in `last-crash.json`, and on stderr.
        panic!("Tauri failed to start: {error}");
    }
}

fn prepare_data_dir(path: tauri::Result<PathBuf>) -> std::io::Result<PathBuf> {
    let path = path.map_err(|_| std::io::Error::other(SAVE_MANAGER_UNAVAILABLE_ERROR))?;
    std::fs::create_dir_all(&path)
        .map_err(|_| std::io::Error::other(SAVE_MANAGER_UNAVAILABLE_ERROR))?;
    Ok(path)
}

fn open_save_manager(
    app_data_dir: &Path,
    folders: impl FnOnce() -> Result<DataFolders, String>,
) -> std::io::Result<SaveManager> {
    let mut save_manager =
        SaveManager::init(&app_data_dir.join("saves")).map_err(std::io::Error::other)?;
    // Retrying an unread save can write the index. It must share the lock taken by
    // a copy from the other build so the two writes never interleave (#1640).
    match folders() {
        Ok(folders) => save_manager.guard_index_writes_with(folders.lock_file()),
        Err(error) => log::warn!("[setup] no import lock for the save index: {error}"),
    }
    Ok(save_manager)
}

fn migration_counts(results: &[LegacyMigrationResult]) -> (usize, usize) {
    let mut success = 0;
    let mut failed = 0;
    for result in results {
        match result {
            LegacyMigrationResult::Success { .. } => success += 1,
            LegacyMigrationResult::Failed { .. } => failed += 1,
        }
    }
    (success, failed)
}

#[cfg(feature = "mcp")]
fn start_from_config(
    parsed: Result<Option<mcp_server::McpConfig>, String>,
    start: impl FnOnce(mcp_server::McpConfig) -> std::io::Result<()>,
) -> std::io::Result<()> {
    match parsed {
        Ok(Some(config)) => start(config),
        Ok(None) => Ok(()),
        Err(e) => {
            log::error!("[mcp-config] {}", e);
            Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, e))
        }
    }
}

#[cfg(feature = "mcp")]
fn auto_start_request(config: &mcp_server::McpConfig) -> Option<commands::game::McpNewCareer<'_>> {
    let auto_start = config.auto_start.as_ref()?;
    log::info!(
        "[mcp] Auto-starting: world={}, team={:?}",
        auto_start.world_path,
        auto_start.team_id
    );
    Some(commands::game::McpNewCareer {
        world_source: Some(&auto_start.world_path),
        team_id: auto_start.team_id.as_deref(),
        manager_first_name: config.manager_name.as_deref(),
        manager_last_name: config.manager_last_name.as_deref(),
        manager_nationality: config.manager_nationality.as_deref(),
        options: auto_start.options.clone(),
    })
}

#[cfg(feature = "mcp")]
fn auto_start_save_id(started: Result<Option<String>, String>) -> std::io::Result<String> {
    started
        .and_then(|save_id| {
            save_id.ok_or_else(|| commands::game::AUTO_START_NEEDS_CLUB_ERROR.to_string())
        })
        .map_err(|e| {
            log::error!("[mcp] Bootstrap failed: {}", e);
            std::io::Error::other(format!("MCP auto-start failed: {}", e))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Given a missing data folder, when setup prepares it, then the full path exists.
    #[test]
    fn setup_creates_the_app_data_folder_and_its_parents() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("data").join("app");

        let prepared = prepare_data_dir(Ok(path.clone())).unwrap();

        assert_eq!(prepared, path);
        assert!(prepared.is_dir());
    }

    /// Given no app data path, when setup asks for it, then it reports the save manager error.
    #[test]
    fn a_missing_data_path_stops_setup_with_the_save_manager_error() {
        let error = prepare_data_dir(Err(tauri::Error::UnknownPath)).unwrap_err();

        assert_eq!(error.kind(), std::io::ErrorKind::Other);
        assert_eq!(error.to_string(), "be.error.saveManagerUnavailable");
    }

    /// Given a file in place of the data folder, when setup tries to create the folder,
    /// then it reports the same save manager error.
    #[test]
    fn a_blocked_data_folder_stops_setup_with_the_save_manager_error() {
        let file = tempfile::NamedTempFile::new().unwrap();

        let error = prepare_data_dir(Ok(file.path().to_path_buf())).unwrap_err();

        assert_eq!(error.kind(), std::io::ErrorKind::Other);
        assert_eq!(error.to_string(), "be.error.saveManagerUnavailable");
    }

    /// Given an unreadable index, when setup opens the saves, then it keeps the index error
    /// and stops before looking for the import lock.
    #[test]
    fn a_broken_save_index_stops_setup_before_the_lock_lookup() {
        let root = tempfile::tempdir().unwrap();
        let saves = root.path().join("saves");
        std::fs::create_dir(&saves).unwrap();
        std::fs::write(saves.join("save_index.json"), b"{").unwrap();

        let Err(error) = open_save_manager(root.path(), || panic!("unexpected lock lookup")) else {
            panic!("the index is invalid");
        };

        assert_eq!(error.kind(), std::io::ErrorKind::Other);
        assert_eq!(error.to_string(), "be.error.saveIndex.loadFailed");
    }

    /// Given no path for the import lock, when setup opens the saves, then the menu can list them.
    #[test]
    fn a_failed_lock_lookup_still_allows_listing_saves() {
        let root = tempfile::tempdir().unwrap();

        let mut saves = open_save_manager(root.path(), || Err("no data path".into())).unwrap();

        assert!(saves.load_saves().unwrap().is_empty());
        assert!(root.path().join("saves/save_index.json").is_file());
    }

    /// Given a copy holding this build's lock, when the menu lists saves without an index,
    /// then the index is written only after the copy finishes.
    #[test]
    fn the_startup_save_manager_defers_index_rebuild_during_an_import() {
        let root = tempfile::tempdir().unwrap();
        let channel = ReleaseChannel::Nightly;
        let data = root.path().join(channel.identifier());
        let folders = DataFolders::under(root.path(), channel);
        let lock = folders.lock_file();
        let mut saves = open_save_manager(&data, || Ok(folders)).unwrap();
        let import = db::save_index_manager::try_lock_import(&lock)
            .unwrap()
            .unwrap();
        let index = data.join("saves/save_index.json");

        saves.load_saves().unwrap();
        assert!(!index.exists());
        drop(import);
        saves.load_saves().unwrap();
        assert!(index.is_file());
    }

    /// Given two migrated saves and one failure, when setup reports the migration,
    /// then it counts each outcome separately in success and failure order.
    #[test]
    fn migration_counts_successes_before_failures() {
        let migrated = |id: &str| LegacyMigrationResult::Success {
            old_id: id.into(),
            new_id: format!("new-{id}"),
            name: id.into(),
        };
        let failed = LegacyMigrationResult::Failed {
            old_id: "b".into(),
            name: "b".into(),
            reason: "invalid save".into(),
        };

        assert_eq!(
            migration_counts(&[migrated("a"), failed, migrated("c")]),
            (2, 1)
        );
    }

    /// Given an empty legacy database, when setup counts the results, then both counts are zero.
    #[test]
    fn an_empty_migration_has_no_successes_or_failures() {
        assert_eq!(migration_counts(&[]), (0, 0));
    }
}

#[cfg(all(test, feature = "mcp"))]
mod mcp_startup_tests {
    use super::{auto_start_request, auto_start_save_id, start_from_config};
    use crate::commands::game::AUTO_START_NEEDS_CLUB_ERROR;
    use crate::mcp_server::config::parse_mcp_config_from_iter;
    use std::io::ErrorKind;

    /// Given no port, when setup checks the arguments, then it skips the server and continues.
    #[test]
    fn setup_skips_the_server_without_a_port() {
        let parsed = parse_mcp_config_from_iter(["--no-gui"]);

        start_from_config(parsed, |_| panic!("unexpected server start")).unwrap();
    }

    /// Given a port alone, when setup starts the server, then it uses that port without a career.
    #[test]
    fn a_port_alone_starts_the_server_without_a_career() {
        let parsed = parse_mcp_config_from_iter(["--mcp-port", "4321"]);
        let mut port = None;

        start_from_config(parsed, |config| {
            port = Some(config.port);
            assert!(auto_start_request(&config).is_none());
            Ok(())
        })
        .unwrap();

        assert_eq!(port, Some(4321));
    }

    /// Given an unknown mode, when setup checks the arguments, then it stops with the parser's
    /// message and never starts the server.
    #[test]
    fn invalid_server_arguments_stop_setup_with_the_parser_message() {
        let parsed = parse_mcp_config_from_iter(["--mcp-port", "4321", "--mcp-mode", "other"]);

        let error = start_from_config(parsed, |_| panic!("unexpected server start")).unwrap_err();

        assert_eq!(error.kind(), ErrorKind::InvalidInput);
        assert_eq!(
            error.to_string(),
            "Invalid --mcp-mode 'other' (expected 'sandbox' or 'competition')"
        );
    }

    /// Given a world, club, manager and season, when auto-start builds the request,
    /// then it passes every choice to career creation.
    #[test]
    fn auto_start_keeps_the_world_club_manager_and_season_choices() {
        let config = parse_mcp_config_from_iter([
            "--mcp-port",
            "4321",
            "--mcp-auto-start",
            "cup.json,club_7",
            "--manager-name",
            "Jo",
            "--manager-last-name",
            "Lima",
            "--manager-nationality",
            "Brazil",
            "--mcp-seed",
            "791",
            "--mcp-start-year",
            "2031",
            "--mcp-start-phase",
            "midSeason",
        ])
        .unwrap()
        .unwrap();

        let request = auto_start_request(&config).unwrap();

        assert_eq!(request.world_source, Some("cup.json"));
        assert_eq!(request.team_id, Some("club_7"));
        assert_eq!(request.manager_first_name, Some("Jo"));
        assert_eq!(request.manager_last_name, Some("Lima"));
        assert_eq!(request.manager_nationality, Some("Brazil"));
        assert_eq!(request.options.seed, Some(791));
        assert_eq!(request.options.start_year, Some(2031));
        assert_eq!(request.options.start_phase.as_deref(), Some("midSeason"));
    }

    /// Given a saved career, when auto-start finishes, then it reports that save's id.
    #[test]
    fn auto_start_returns_the_created_save_id() {
        assert_eq!(
            auto_start_save_id(Ok(Some("save-7".into()))).unwrap(),
            "save-7"
        );
    }

    /// Given a career with no save, when auto-start finishes, then setup stops with the club hint.
    #[test]
    fn auto_start_requires_a_saved_career() {
        let error = auto_start_save_id(Ok(None)).unwrap_err();

        assert_eq!(error.kind(), ErrorKind::Other);
        assert_eq!(
            error.to_string(),
            format!("MCP auto-start failed: {AUTO_START_NEEDS_CLUB_ERROR}")
        );
    }

    /// Given a requested server, when career creation fails, then setup stops with the cause.
    #[test]
    fn a_failed_auto_start_stops_setup_with_the_original_cause() {
        let parsed =
            parse_mcp_config_from_iter(["--mcp-port", "4321", "--mcp-auto-start", "cup.json"]);

        let error = start_from_config(parsed, |_| {
            auto_start_save_id(Err("world unavailable".into()))?;
            Ok(())
        })
        .unwrap_err();

        assert_eq!(error.kind(), ErrorKind::Other);
        assert_eq!(
            error.to_string(),
            "MCP auto-start failed: world unavailable"
        );
    }
}
