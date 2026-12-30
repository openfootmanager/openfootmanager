//! Lets a test call an MCP tool itself, with the context the server hands it.
//!
//! A tool takes an `McpContext`, which holds an `AppHandle`, so a test could only reach the
//! functions below it. `mock_app()` is the app; the tools are generic over its runtime.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use db::save_manager::SaveManager;
use domain::stats::StatsState;
use ofm_core::game::Game;
use ofm_core::state::StateManager;
use tauri::test::{mock_app, MockRuntime};
use tauri::{App, Listener};

use crate::mcp_server::config::{McpConfig, McpMode};
use crate::mcp_server::context::McpContext;
use crate::SaveManagerState;

/// A sandbox server's context over `state` and `save_manager`.
pub(crate) fn context(
    app: &App<MockRuntime>,
    state: StateManager,
    save_manager: SaveManager,
) -> Arc<McpContext<MockRuntime>> {
    Arc::new(McpContext {
        state_manager: Arc::new(state),
        save_manager_state: Arc::new(SaveManagerState(Mutex::new(save_manager))),
        app_handle: app.handle().clone(),
        config: McpConfig {
            port: 0,
            mode: McpMode::Sandbox,
            disabled_tools: Vec::new(),
            auto_start: None,
            no_gui: true,
            min_tick_delay_ms: 0,
            auto_save_interval_days: 0,
            manager_name: None,
            manager_last_name: None,
            manager_nationality: None,
            allowed_hosts: Vec::new(),
            dev_full_state: false,
        },
    })
}

/// A mock app with a tool context over its own empty save folder, counting the
/// `game-state-changed` events the tools send the screens.
pub(crate) struct McpTestApp {
    pub ctx: Arc<McpContext<MockRuntime>>,
    changes: Arc<AtomicUsize>,
    _app: App<MockRuntime>,
    _saves: tempfile::TempDir,
}

impl McpTestApp {
    pub fn new(state: StateManager) -> Self {
        let saves = tempfile::tempdir().expect("temp dir");
        let save_manager = SaveManager::init(saves.path()).expect("save manager");
        let app = mock_app();
        let changes = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&changes);
        app.listen("game-state-changed", move |_| {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        Self {
            ctx: context(&app, state, save_manager),
            changes,
            _app: app,
            _saves: saves,
        }
    }

    /// `game` installed as the active career, unsaved.
    pub fn with_game(game: Game) -> Self {
        let state = StateManager::new();
        crate::application::career::install_career(&state, game, StatsState::default(), None);
        Self::new(state)
    }

    /// [`Self::with_game`] on a server started for a competition.
    pub fn in_competition_mode(game: Game) -> Self {
        let mut app = Self::with_game(game);
        Arc::get_mut(&mut app.ctx)
            .expect("nothing else holds the context yet")
            .config
            .mode = McpMode::Competition;
        app
    }

    /// How many times the screens were told the game changed.
    pub fn changes_announced(&self) -> usize {
        self.changes.load(Ordering::SeqCst)
    }

    pub fn game(&self) -> Game {
        self.ctx
            .state_manager
            .get_game(|game| game.clone())
            .expect("an active game")
    }

    /// The match statistics of the active career, as JSON: `StatsState` has no equality.
    pub fn stats(&self) -> serde_json::Value {
        self.ctx
            .state_manager
            .get_stats_state(stats_json)
            .expect("the active career's statistics")
    }

    pub fn saved_stats(&self, save_id: &str) -> serde_json::Value {
        let stats = self
            .ctx
            .save_manager_state
            .0
            .lock()
            .expect("save manager lock")
            .load_stats_state(save_id)
            .expect("the save's statistics");
        stats_json(&stats)
    }

    pub fn saved_game(&self, save_id: &str) -> Game {
        self.ctx
            .save_manager_state
            .0
            .lock()
            .expect("save manager lock")
            .load_game(save_id)
            .expect("the save")
    }
}

pub(crate) fn stats_json(stats: &StatsState) -> serde_json::Value {
    serde_json::to_value(stats).expect("statistics serialize")
}
