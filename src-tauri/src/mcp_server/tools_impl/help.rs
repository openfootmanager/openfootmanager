//! MCP tool implementations: help

use mcp_results::help::{Pong, ToolCategories, ToolCategory, ToolSearch, ToolSummary};

use crate::mcp_server::config::McpConfig;
use crate::mcp_server::tools::tool_catalog;

pub fn ping() -> Pong {
    Pong {
        message: "Pong! OpenFoot Manager MCP server is alive.".to_string(),
    }
}

fn visible_tools(
    config: &McpConfig,
) -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    let hidden = config.hidden_tools();
    tool_catalog()
        .into_iter()
        .filter(move |(name, _, _)| !hidden.iter().any(|tool| tool == *name))
}

pub fn help_find_tool(config: &McpConfig, query: String) -> ToolSearch {
    let query_lower = query.to_lowercase();

    let tools = visible_tools(config)
        .filter(|(name, desc, _cat)| {
            name.contains(&query_lower) || desc.to_lowercase().contains(&query_lower)
        })
        .map(|(name, description, category)| ToolSummary {
            name: name.to_string(),
            category: category.to_string(),
            description: description.to_string(),
        })
        .collect();

    ToolSearch { query, tools }
}

// ─── help_list_categories ───────────────────────────────────────────────────

pub fn help_list_categories(config: &McpConfig) -> ToolCategories {
    // Grouped by category in the order each is first seen.
    let mut categories: Vec<ToolCategory> = Vec::new();
    for (name, _desc, category) in visible_tools(config) {
        match categories.iter_mut().find(|entry| entry.name == category) {
            Some(entry) => entry.tools.push(name.to_string()),
            None => categories.push(ToolCategory {
                name: category.to_string(),
                tools: vec![name.to_string()],
            }),
        }
    }
    ToolCategories { categories }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp_server::config::parse_mcp_config_from_iter;
    use std::collections::BTreeSet;

    /// Given competition rules and tools disabled at launch,
    /// when an agent searches and lists categories,
    /// then both show exactly the tools left in the router.
    #[test]
    fn both_help_tools_show_only_available_tools() {
        let config = parse_mcp_config_from_iter([
            "--mcp-port",
            "3001",
            "--mcp-mode",
            "competition",
            "--mcp-auto-start",
            "world.json",
            "--mcp-disable-tools",
            "ping,game_save",
        ])
        .unwrap()
        .unwrap();
        let hidden = config.hidden_tools();
        let expected: BTreeSet<_> = tool_catalog()
            .into_iter()
            .map(|(name, _, _)| name.to_string())
            .filter(|name| !hidden.contains(name))
            .collect();
        assert!(expected.contains("game_list_saves"));
        assert!(!expected.contains("game_load_save"));
        assert!(!expected.contains("game_save"));

        let categories = help_list_categories(&config);
        assert!(categories
            .categories
            .iter()
            .all(|group| !group.tools.is_empty()));
        let listed: BTreeSet<_> = categories
            .categories
            .into_iter()
            .flat_map(|group| group.tools)
            .collect();
        assert_eq!(listed, expected);
        for (name, _, _) in tool_catalog() {
            let search = help_find_tool(&config, name.to_string());
            assert_eq!(
                search.tools.iter().any(|tool| tool.name == name),
                expected.contains(name),
                "{name}"
            );
            assert!(search
                .tools
                .iter()
                .all(|tool| expected.contains(&tool.name)));
        }
    }

    /// Given category help is disabled, when a search has no matches,
    /// then it does not suggest calling the missing tool.
    #[test]
    fn an_empty_search_does_not_recommend_disabled_help() {
        let config = parse_mcp_config_from_iter([
            "--mcp-port",
            "3001",
            "--mcp-disable-tools",
            "help_list_categories",
        ])
        .unwrap()
        .unwrap();
        let search = help_find_tool(&config, "no-such-tool".into());
        assert!(search.tools.is_empty());
        assert!(!search.to_string().contains("help_list_categories"));
    }
}
