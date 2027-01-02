use std::sync::Arc;

use rmcp::handler::server::tool::ToolRoute;
use rmcp::model::CallToolResult;

use crate::mcp_server::config::McpConfig;
use crate::mcp_server::context::McpContext;
use crate::mcp_server::result::Failure;

use registrar::Registrar;

// Invalid arguments already carry a structured refusal for the caller.
macro_rules! parameter {
    ($read:expr) => {
        match $read {
            Ok(value) => value,
            Err(e) => return Ok(e),
        }
    };
}

mod club;
mod contracts;
mod game;
mod help;
mod inbox;
mod info;
mod live_match;
mod params;
mod registrar;
mod schema;
mod scouting;
mod season;
mod squad;
mod time;
mod training;
mod transfers;

pub type OfmToolRouter = rmcp::handler::server::tool::ToolRouter<Arc<McpContext>>;

fn err_result(e: &str) -> CallToolResult {
    Failure::from_backend_error(e).into_result()
}

pub fn build_tool_router(config: &McpConfig, disabled: &[String]) -> OfmToolRouter {
    let mut router = OfmToolRouter::new();
    for route in registrations(config) {
        if !disabled.iter().any(|name| name == route.name()) {
            router.add_route(route);
        }
    }
    router
}

// The original order interleaves areas. Keep it here, independent of the order in help.
fn registrations(config: &McpConfig) -> Vec<ToolRoute<Arc<McpContext>>> {
    let mut routes = Registrar::default();
    help::register_ping(&mut routes);
    info::register_overview(&mut routes);
    training::register_settings(&mut routes);
    squad::register_overview(&mut routes);
    inbox::register_bulk_actions(&mut routes);
    club::register_staff_list(&mut routes);
    season::register_status(&mut routes);
    game::register_save(&mut routes);
    time::register_advance(&mut routes);
    squad::register_set_pieces(&mut routes);
    season::register_advance(&mut routes);
    time::register_match_day(&mut routes);
    club::register_board(&mut routes);
    scouting::register_reports(&mut routes);
    season::register_awards_and_jobs(&mut routes);
    game::register_exit(&mut routes);
    info::register_player(&mut routes);
    inbox::register_message_actions(&mut routes);
    transfers::register_listings(&mut routes);
    contracts::register_termination(&mut routes);
    club::register_staff_changes(&mut routes);
    game::register_selection(&mut routes);
    season::register_application(&mut routes);
    scouting::register_cancellation(&mut routes);
    squad::register_lineup(&mut routes);
    squad::register_roles(&mut routes);
    training::register_team_plan(&mut routes);
    training::register_players(&mut routes);
    transfers::register_bids(&mut routes);
    transfers::register_responses(&mut routes);
    transfers::register_market(&mut routes);
    transfers::register_free_agents(&mut routes);
    contracts::register_renewals(&mut routes);
    contracts::register_preview_and_exit(&mut routes);
    inbox::register_messages(&mut routes);
    inbox::register_reply(&mut routes);
    club::register_facility(&mut routes);
    help::register(&mut routes, config);
    info::register_histories(&mut routes);
    info::register_standings_and_finances(&mut routes);
    scouting::register_assignments(&mut routes);
    scouting::register_reassignment(&mut routes);
    game::register_new_career(&mut routes);
    game::register_export(&mut routes);
    info::register_state(&mut routes);
    game::register_files(&mut routes);
    live_match::register(&mut routes);
    live_match::register_shootout_and_finish(&mut routes);
    live_match::register_talks(&mut routes);
    routes.into_routes()
}

type CatalogEntry = (&'static str, &'static str, &'static str);

/// To add a tool, keep the route and its help entry together.
/// 1. Register it in the matching area under `tools/` with its input schema.
/// 2. Add (name, description, category) to the same area's catalog so help can find it.
/// 3. Implement it in the matching `tools_impl/` module.
/// 4. Emit `game-state-changed` through `ctx.app_handle` if it changes state.
/// 5. Add any competition restriction to `McpMode::disabled_tools` in config.rs.
/// 6. Update the tables and counts in docs/MCP_SERVER.md.
/// 7. Add a CATALOG entry and typed method in crates/mcp-e2e/src/tools.rs.
pub fn tool_catalog() -> Vec<CatalogEntry> {
    // Help presents categories in the order it first sees them.
    [
        help::UTILITY,
        info::CATALOG,
        time::CATALOG,
        squad::CATALOG,
        training::CATALOG,
        transfers::CATALOG,
        contracts::CATALOG,
        inbox::CATALOG,
        club::CATALOG,
        scouting::CATALOG,
        season::CATALOG,
        game::CATALOG,
        info::GAME_STATUS,
        live_match::CATALOG,
        season::JOBS,
        help::CATALOG,
    ]
    .concat()
}

#[cfg(test)]
mod tests;
