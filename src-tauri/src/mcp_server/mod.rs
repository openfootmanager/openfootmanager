mod backend_text;
pub mod config;
pub mod context;
mod formatting;
mod result;
mod server;
pub mod tools;
pub mod tools_impl;
mod transport;

use std::io;
use std::sync::Arc;

use ofm_core::state::StateManager;
use tauri::{Emitter, Manager};

use crate::commands::game::{start_career_for_mcp, McpNewCareer, AUTO_START_NEEDS_CLUB_ERROR};
use crate::SaveManagerState;

pub use config::McpConfig;

// The log plugin prints the target on every line. Keep the crate root used before
// startup moved here, distinct from the running server's own target.
const STARTUP_LOG_TARGET: &str = env!("CARGO_CRATE_NAME");

pub(crate) fn start_if_requested(app: &tauri::App) -> io::Result<()> {
    start_from_config(config::parse_mcp_config_from_args(), |mcp_config| {
        let state = app.state::<Arc<StateManager>>().inner().clone();
        let saves = app.state::<Arc<SaveManagerState>>().inner().clone();
        let app_handle = app.handle().clone();

        if let Some(request) = auto_start_request(&mcp_config) {
            let started = start_career_for_mcp(&state, &saves, &request);
            let save_id = auto_start_save_id(started.map(|career| career.save_id))?;
            log::info!(target: STARTUP_LOG_TARGET, "[mcp] Bootstrap complete, save_id={}", save_id);
            // A missed window event must not stop a saved career from starting.
            let _ = app_handle.emit("game-state-changed", ());
        }

        let mcp_port = mcp_config.port;
        tauri::async_runtime::spawn(async move {
            if let Err(e) = start_mcp_server(mcp_config, state, saves, app_handle).await {
                log::error!(target: STARTUP_LOG_TARGET, "[mcp] MCP server failed on port {mcp_port}: {e}");
            }
        });

        log::info!(target: STARTUP_LOG_TARGET, "[mcp] Starting MCP server on port {}", mcp_port);
        Ok(())
    })
}

fn start_from_config(
    parsed: Result<Option<McpConfig>, String>,
    start: impl FnOnce(McpConfig) -> io::Result<()>,
) -> io::Result<()> {
    match parsed {
        Ok(Some(config)) => start(config),
        Ok(None) => Ok(()),
        Err(e) => {
            log::error!(target: STARTUP_LOG_TARGET, "[mcp-config] {}", e);
            Err(io::Error::new(io::ErrorKind::InvalidInput, e))
        }
    }
}

fn auto_start_request(config: &McpConfig) -> Option<McpNewCareer<'_>> {
    let auto_start = config.auto_start.as_ref()?;
    log::info!(target: STARTUP_LOG_TARGET,
        "[mcp] Auto-starting: world={}, team={:?}",
        auto_start.world_path,
        auto_start.team_id
    );
    Some(McpNewCareer {
        world_source: Some(&auto_start.world_path),
        team_id: auto_start.team_id.as_deref(),
        manager_first_name: config.manager_name.as_deref(),
        manager_last_name: config.manager_last_name.as_deref(),
        manager_nationality: config.manager_nationality.as_deref(),
        options: auto_start.options.clone(),
    })
}

fn auto_start_save_id(started: Result<Option<String>, String>) -> io::Result<String> {
    started
        .and_then(|save_id| save_id.ok_or_else(|| AUTO_START_NEEDS_CLUB_ERROR.to_string()))
        .map_err(|e| {
            log::error!(target: STARTUP_LOG_TARGET, "[mcp] Bootstrap failed: {}", e);
            io::Error::other(format!("MCP auto-start failed: {}", e))
        })
}

async fn start_mcp_server(
    config: McpConfig,
    state_manager: Arc<StateManager>,
    saves: Arc<SaveManagerState>,
    app_handle: tauri::AppHandle,
) -> io::Result<()> {
    let port = config.port;
    let allowed_hosts = config.allowed_hosts.clone();
    let handler =
        server::OfmMcpHandler::new(config, state_manager, saves.clone(), app_handle.clone());

    transport::serve(
        port,
        handler,
        allowed_hosts,
        shutdown_signal(),
        move |reason| {
            if reason == transport::Shutdown::TimedOut {
                log::warn!("[mcp] Timed out waiting for clients on port {port} to disconnect");
            }
            tauri::async_runtime::spawn_blocking(move || {
                exit_after_save(&saves, || app_handle.exit(0));
            });
        },
    )
    .await
}

fn exit_after_save(saves: &SaveManagerState, exit: impl FnOnce()) {
    // The lock covers the checksum and index update after the database commit, too.
    // Only the network wait is bounded. A slow disk must get to finish the write.
    match saves.0.lock() {
        Ok(mut manager) => manager.stop_accepting_saves(),
        Err(_) => log::error!("[mcp] Save manager unavailable during shutdown"),
    }
    exit();
}

#[cfg(unix)]
async fn shutdown_signal() -> io::Result<()> {
    use tokio::signal::unix::{signal, SignalKind};

    let mut terminate = signal(SignalKind::terminate())?;
    tokio::select! {
        result = tokio::signal::ctrl_c() => result,
        received = terminate.recv() => received.ok_or_else(|| io::Error::other("SIGTERM listener closed")),
    }
}

#[cfg(not(unix))]
async fn shutdown_signal() -> io::Result<()> {
    tokio::signal::ctrl_c().await
}

#[cfg(test)]
mod tests {
    use super::{auto_start_request, auto_start_save_id, start_from_config};
    use crate::commands::game::testkit::make_bootstrap_test_game;
    use crate::commands::game::AUTO_START_NEEDS_CLUB_ERROR;
    use crate::mcp_server::config::parse_mcp_config_from_iter;
    use std::io::ErrorKind;

    /// Given a save under the manager lock, when shutdown races it,
    /// then the exit callback sees the completed save and cannot start another one.
    #[test]
    fn exit_waits_for_the_writer_and_refuses_later_saves() {
        use db::save_manager::SaveManager;
        use std::sync::Mutex;

        let dir = tempfile::tempdir().unwrap();
        let saves = crate::SaveManagerState(Mutex::new(SaveManager::init(dir.path()).unwrap()));
        let mut game = make_bootstrap_test_game();
        let mut writer = saves.0.lock().unwrap();
        let id = writer.create_save(&game, "Career").unwrap();
        game.manager.reputation = 731;

        std::thread::scope(|scope| {
            let exit = scope.spawn(|| {
                let mut requested = false;
                super::exit_after_save(&saves, || {
                    let mut reader = SaveManager::init(dir.path()).unwrap();
                    assert_eq!(reader.load_game(&id).unwrap().manager.reputation, 731);
                    let mut late = saves.0.try_lock().unwrap();
                    assert_eq!(
                        late.save_game(&game, &id).unwrap_err(),
                        crate::SAVE_MANAGER_UNAVAILABLE_ERROR
                    );
                    requested = true;
                });
                assert!(requested);
            });
            writer.save_game(&game, &id).unwrap();
            drop(writer);
            exit.join().unwrap();
        });
    }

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
