use super::params::{optional_text_param, optional_u64_param, require_string_param};
use super::schema::{build_schema, player_id_schema, team_id_schema};
use super::{err_result, CatalogEntry, Registrar};
use crate::mcp_server::result::success;
use crate::mcp_server::tools_impl;
use std::sync::Arc;

const INFO_FIXTURES_DESCRIPTION: &str =
    "Your club's upcoming fixtures and five most recent results \
    across leagues and cups. Each scheduled match lists the competition_id of the competition \
    that holds it and the fixture_id of the match itself. Pass both from today's row to match_start.";
const INFO_STANDINGS_DESCRIPTION: &str =
    "League table with goal difference: your own league's, or \
    another's by competition_id. Between two seasons it is last season's final table, marked so, \
    with the date the new season starts.";

const INFO_MATCH_REPORT_DESCRIPTION: &str = "One match's statistics and events, for the matches \
    info_game_state sends without a report. Send competition_id = game.competitions[i].id and \
    fixture_id = game.competitions[i].fixtures[j].id from its reply. It also finds a \
    match of a finished season. Not available in competition mode.";

fn info_match_report_schema() -> Arc<serde_json::Map<String, serde_json::Value>> {
    build_schema(
        &[
            (
                "competition_id",
                "string",
                "game.competitions[i].id in info_game_state's reply",
            ),
            (
                "fixture_id",
                "string",
                "game.competitions[i].fixtures[j].id, from the same competition",
            ),
        ],
        &["competition_id", "fixture_id"],
    )
}

pub(super) fn register_overview(routes: &mut Registrar) {
    routes.simple(
        "game_is_finished",
        "Check if the season/game is complete",
        tools_impl::info::game_is_finished,
    );
    routes.simple(
        "info_game_summary",
        "High-level game overview: date, position, finances, next match",
        tools_impl::info::info_game_summary,
    );
    routes.simple(
        "info_fixtures",
        INFO_FIXTURES_DESCRIPTION,
        tools_impl::info::info_fixtures,
    );
    routes.simple(
        "info_finances",
        "Financial overview + ledger",
        tools_impl::info::info_finances,
    );
    routes.simple(
        "info_news",
        "Recent news articles (headline and body)",
        tools_impl::info::info_news,
    );
    routes.simple(
        "info_season_context",
        "Season phase and transfer window status",
        tools_impl::info::info_season_context,
    );
    routes.simple(
        "info_match_preview",
        "Preview of next match (opponent, form, squad overview)",
        tools_impl::info::info_match_preview,
    );
}

pub(super) fn register_player(routes: &mut Registrar) {
    routes.id(
        "info_player_profile",
        "Player card and your club's resumed transfer feedback (offer ID, round, mood, tension and patience). Player details depend on what your club knows: your own players in full, a rival in your division by rating and attributes, a scouted player as the scout reported him, anyone else by identity only",
        player_id_schema(),
        "player_id",
        tools_impl::info::info_player_profile
    );
    routes.id(
        "info_player_stats",
        "Season + career stats for a player",
        player_id_schema(),
        "player_id",
        tools_impl::info::info_player_stats,
    );
}

pub(super) fn register_histories(routes: &mut Registrar) {
    routes.custom(
        "info_player_match_history",
        "Match-by-match stats for a player",
        build_schema(
            &[
                ("player_id", "string", "Player entity ID"),
                ("limit", "integer", "Max matches to return"),
            ],
            &["player_id"],
        ),
        |ctx, args| {
            let pid = match require_string_param(args, "player_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let limit = parameter!(optional_u64_param(args, "limit")).map(|n| n as usize);
            match tools_impl::info::info_player_match_history(ctx, pid, limit) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        },
    );

    routes.id(
        "info_team_profile",
        "Detailed team view (squad, form, finances)",
        team_id_schema(),
        "team_id",
        tools_impl::info::info_team_profile,
    );

    routes.id(
        "info_team_stats",
        "Season stats for a team",
        team_id_schema(),
        "team_id",
        tools_impl::info::info_team_stats,
    );

    routes.custom(
        "info_team_match_history",
        "Match-by-match stats for a team",
        build_schema(
            &[
                ("team_id", "string", "Team entity ID"),
                ("limit", "integer", "Max matches to return"),
            ],
            &["team_id"],
        ),
        |ctx, args| {
            let tid = match require_string_param(args, "team_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let limit = parameter!(optional_u64_param(args, "limit")).map(|n| n as usize);
            match tools_impl::info::info_team_match_history(ctx, tid, limit) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        },
    );
}

pub(super) fn register_standings_and_finances(routes: &mut Registrar) {
    routes.custom(
        "info_standings",
        INFO_STANDINGS_DESCRIPTION,
        build_schema(
            &[(
                "competition_id",
                "string",
                "The league's id. Omit it for your own league. An unknown id is answered with the leagues there are"
            )],
            &[]
        ),
        |ctx, args| {
            let competition_id = parameter!(optional_text_param(args, "competition_id"));
            match tools_impl::info::info_standings(ctx, competition_id) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    routes.custom(
        "info_finance_snapshot",
        "Detailed financial snapshot",
        build_schema(
            &[(
                "team_id",
                "string",
                "Your own club's ID (omit it; other clubs' finances are not public)",
            )],
            &[],
        ),
        |ctx, args| {
            let tid = parameter!(optional_text_param(args, "team_id"));
            match tools_impl::info::info_finance_snapshot(ctx, tid) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        },
    );
}

pub(super) fn register_state(routes: &mut Registrar) {
    // info_game_state is hidden in competition mode because it exposes other clubs.
    routes.simple(
        "info_game_state",
        "Full game state as JSON (useful for programmatic access; other clubs' match reports are left out, see info_match_report; not available in competition mode)",
        tools_impl::info::info_game_state
    );

    // The same restriction covers reports omitted from the full state.
    routes.custom(
        "info_match_report",
        INFO_MATCH_REPORT_DESCRIPTION,
        info_match_report_schema(),
        |ctx, args| {
            let competition_id = match require_string_param(args, "competition_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let fixture_id = match require_string_param(args, "fixture_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::info::info_match_report(ctx, competition_id, fixture_id) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        },
    );

    // Only the end-to-end harness gets this view, with --dev-full-state outside competition mode.
    routes.simple(
        "dev_full_game_state",
        "Test infrastructure: the whole game as JSON, every club's players at their exact ratings. Only with --dev-full-state, never in competition mode",
        tools_impl::info::dev_full_game_state
    );
}

pub(super) const CATALOG: &[CatalogEntry] = &[
        (
            "info_game_summary",
            "High-level overview: date, league position, finances, next match, unread messages",
            "Information",
        ),
        (
            "info_game_state",
            "Full game state as JSON (programmatic access), without other clubs' match reports; not in competition mode",
            "Information",
        ),
        (
            "info_match_report",
            INFO_MATCH_REPORT_DESCRIPTION,
            "Information",
        ),
        (
            "dev_full_game_state",
            "Test infrastructure: the whole game as JSON; only with --dev-full-state",
            "Information",
        ),
        (
            "info_standings",
            INFO_STANDINGS_DESCRIPTION,
            "Information",
        ),
        ("info_fixtures", INFO_FIXTURES_DESCRIPTION, "Information"),
        (
            "info_match_preview",
            "Next opponent details, form, and standings comparison",
            "Information",
        ),
        (
            "info_player_profile",
            "Player card limited to what your club knows, with resumed transfer feedback for your negotiations",
            "Information",
        ),
        (
            "info_player_stats",
            "Player season and career statistics",
            "Information",
        ),
        (
            "info_team_profile",
            "Detailed team view with squad summary",
            "Information",
        ),
        ("info_team_stats", "Team season statistics", "Information"),
        (
            "info_finances",
            "Financial overview with budget breakdown",
            "Information",
        ),
        ("info_news", "Recent news articles with their text", "Information"),
        (
            "info_season_context",
            "Season phase and transfer window status",
            "Information",
        ),
        (
            "info_finance_snapshot",
            "Detailed financial snapshot",
            "Information",
        ),
        (
            "info_player_match_history",
            "Match-by-match stats for a player",
            "Information",
        ),
        (
            "info_team_match_history",
            "Match-by-match stats for a team",
            "Information",
        ),
];

pub(super) const GAME_STATUS: &[CatalogEntry] = &[(
    "game_is_finished",
    "Check if game is finished",
    "Game Lifecycle",
)];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp_server::tools::tool_catalog;

    /// Given an agent looking for "recent results"
    /// When it searches the catalog, which matches a phrase of the description
    /// Then `info_fixtures` is described by it
    #[test]
    fn the_fixtures_tool_is_found_by_recent_results() {
        assert!(tool_catalog()
            .iter()
            .any(|(name, description, _)| *name == "info_fixtures"
                && description.contains("recent results")));
    }

    /// Given the info_match_report tool as an agent lists it and as it finds it in the help
    /// When the agent reads which ids to send
    /// Then each place says where in info_game_state's reply they are
    #[test]
    fn a_match_reports_ids_are_named_by_their_place_in_the_game_state() {
        let (_, help, _) = tool_catalog()
            .into_iter()
            .find(|(name, _, _)| *name == "info_match_report")
            .unwrap();
        let schema = info_match_report_schema();
        let properties = &schema["properties"];
        for (id, place) in [
            ("competition_id", "game.competitions[i].id"),
            ("fixture_id", "game.competitions[i].fixtures[j].id"),
        ] {
            let parameter = properties[id]["description"].as_str().unwrap();
            assert!(parameter.contains(place), "{parameter}");
            assert!(help.contains(&format!("{id} = {place}")), "{help}");
        }
    }
}
