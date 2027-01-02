use super::params::require_string_param;
use super::schema::{build_schema, empty_input_schema};
use super::{CatalogEntry, Registrar};
use crate::mcp_server::config::McpConfig;
use crate::mcp_server::result::success;
use crate::mcp_server::tools_impl;

pub(super) fn register_ping(routes: &mut Registrar) {
    routes.simple(
        "ping",
        "Check if the MCP server is alive and responding",
        |_| Ok(tools_impl::help::ping()),
    );
}

pub(super) fn register(routes: &mut Registrar, config: &McpConfig) {
    routes.custom(
        "help_find_tool",
        "Search tools by keyword or description",
        build_schema(&[("query", "string", "Search keyword")], &["query"]),
        |ctx, args| {
            let query = match require_string_param(args, "query") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            Ok(success(tools_impl::help::help_find_tool(
                &ctx.config,
                query,
            )))
        },
    );

    // The set of visible tools stays fixed for this server.
    let categories = tools_impl::help::help_list_categories(config);
    routes.custom(
        "help_list_categories",
        "List all tool categories with counts",
        empty_input_schema(),
        move |_, _| Ok(success(categories)),
    );
}

pub(super) const UTILITY: &[CatalogEntry] =
    &[("ping", "Check if the MCP server is alive", "Utility")];

pub(super) const CATALOG: &[CatalogEntry] = &[
    ("help_find_tool", "Search tools by keyword", "Help"),
    (
        "help_list_categories",
        "List all tool categories with tool counts",
        "Help",
    ),
];
