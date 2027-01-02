use super::params::{
    optional_text_param, optional_u32_param, optional_u64_param, optional_year_param,
    require_string_param,
};
use super::schema::{build_schema, save_id_schema, team_id_schema};
use super::{err_result, CatalogEntry, Registrar};
use crate::mcp_server::result::success;
use crate::mcp_server::tools_impl;

const GAME_NEW_DESCRIPTION: &str =
    "Create a manager and load a world from world_source or generate one with an optional seed, start_year, start_phase and history_depth_years. The last three seasons before the career are played match by match, which takes a while; history_depth_years 0 skips them. Set team_id to start and save at a club. A new manager starts clubless without team_id. Use game_select_team to choose the first club.";
const GAME_LIST_SAVES_DESCRIPTION: &str =
    "List all saved games with manager name, last-played date, and in-game progress";
const GAME_SELECT_TEAM_DESCRIPTION: &str =
    "Choose a club and save the career. This works only for your first club. After leaving a club, use jobs_available to find vacancies and jobs_apply to apply. If a match is open, call match_finish first.";
const GAME_PREVIEW_TEAM_DESCRIPTION: &str =
    "What a club's board would ask of you this season (a league place or the points that go with it, the wage budget) if you began the career there. This works only for your first club, before game_select_team.";

pub(super) fn register_save(routes: &mut Registrar) {
    routes.simple(
        "game_save",
        "Persist current game",
        tools_impl::game::game_save,
    );
}

pub(super) fn register_exit(routes: &mut Registrar) {
    routes.simple(
        "game_exit",
        "Save and return to menu",
        tools_impl::game::game_exit,
    );
}

pub(super) fn register_selection(routes: &mut Registrar) {
    routes.id(
        "game_preview_team",
        GAME_PREVIEW_TEAM_DESCRIPTION,
        team_id_schema(),
        "team_id",
        tools_impl::game::game_preview_team,
    );
    routes.id(
        "game_select_team",
        GAME_SELECT_TEAM_DESCRIPTION,
        team_id_schema(),
        "team_id",
        tools_impl::game::game_select_team,
    );
    routes.id(
        "game_load_save",
        "Load an existing save",
        save_id_schema(),
        "save_id",
        tools_impl::game::game_load_save,
    );
}

pub(super) fn register_new_career(routes: &mut Registrar) {
    routes.custom(
        "game_new",
        GAME_NEW_DESCRIPTION,
        build_schema(
            &[
                ("first_name", "string", "Manager first name"),
                ("last_name", "string", "Manager last name"),
                ("nationality", "string", "Manager nationality"),
                (
                    "world_source",
                    "string",
                    "World JSON path (omit for a generated compact world)"
                ),
                (
                    "seed",
                    "integer",
                    "Generation seed: one seed gives one world for one generator version"
                ),
                (
                    "start_year",
                    "integer",
                    "Year the career opens in (default: the current year)"
                ),
                (
                    "start_phase",
                    "string",
                    "seasonStart (default) or midSeason"
                ),
                (
                    "history_depth_years",
                    "integer",
                    "Seasons before the career, 0 to 24 (default: 12). The last three are played and have scorers and awards; older ones have tables and champions only. 0 gives the world no past and no wait"
                ),
                (
                    "team_id",
                    "string",
                    "First club ID. Omit it to choose a new manager's first club later with game_select_team."
                ),
            ],
            &["first_name", "last_name", "nationality"]
        ),
        |ctx, args| {
            let first = match require_string_param(args, "first_name") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let last = match require_string_param(args, "last_name") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let nat = match require_string_param(args, "nationality") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let world = parameter!(optional_text_param(args, "world_source"));
            let team = parameter!(optional_text_param(args, "team_id"));
            let seed = match optional_u64_param(args, "seed") {
                Ok(seed) => seed,
                Err(e) => return Ok(e),
            };
            let start_year = match optional_year_param(args, "start_year") {
                Ok(year) => year,
                Err(e) => return Ok(e),
            };
            let start_phase = match optional_text_param(args, "start_phase") {
                Ok(phase) => phase,
                Err(e) => return Ok(e),
            };
            let history_depth_years =
                parameter!(optional_u32_param(args, "history_depth_years"));
            let request = crate::commands::game::McpNewCareer {
                world_source: world.as_deref(),
                team_id: team.as_deref(),
                manager_first_name: Some(&first),
                manager_last_name: Some(&last),
                manager_nationality: Some(&nat),
                options: crate::commands::game::McpCareerOptions {
                    seed,
                    start_year,
                    start_phase,
                    history_depth_years,
                },
            };
            match tools_impl::game::game_new(ctx, request) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );
}

pub(super) fn register_export(routes: &mut Registrar) {
    // The server controls the export path.
    routes.simple(
        "game_export_world",
        "Export world to JSON (saved in app data directory with auto-generated filename)",
        tools_impl::game::game_export_world_safe,
    );
}

pub(super) fn register_files(routes: &mut Registrar) {
    routes.simple(
        "game_list_saves",
        GAME_LIST_SAVES_DESCRIPTION,
        tools_impl::game::game_list_saves,
    );

    routes.id(
        "game_delete_save",
        "Permanently delete a saved game and the copies kept from before it was upgraded",
        save_id_schema(),
        "save_id",
        tools_impl::game::game_delete_save,
    );

    routes.simple(
        "game_list_world_databases",
        "List available world databases (built-in random + user JSON files)",
        tools_impl::game::game_list_world_databases,
    );
}

pub(super) const CATALOG: &[CatalogEntry] = &[
    ("game_new", GAME_NEW_DESCRIPTION, "Game Lifecycle"),
    (
        "game_preview_team",
        GAME_PREVIEW_TEAM_DESCRIPTION,
        "Game Lifecycle",
    ),
    (
        "game_select_team",
        GAME_SELECT_TEAM_DESCRIPTION,
        "Game Lifecycle",
    ),
    ("game_load_save", "Load an existing save", "Game Lifecycle"),
    ("game_save", "Persist the current game", "Game Lifecycle"),
    (
        "game_exit",
        "Auto-save and return to menu",
        "Game Lifecycle",
    ),
    (
        "game_export_world",
        "Export world data to JSON",
        "Game Lifecycle",
    ),
    (
        "game_list_saves",
        GAME_LIST_SAVES_DESCRIPTION,
        "Game Lifecycle",
    ),
    (
        "game_delete_save",
        "Permanently delete a saved game and the copies kept from before it was upgraded",
        "Game Lifecycle",
    ),
    (
        "game_list_world_databases",
        "List available world databases",
        "Game Lifecycle",
    ),
];

#[cfg(test)]
mod tests {
    use crate::mcp_server::tools::tool_catalog;

    /// Given a new career, when help describes the start, then it mentions the seed and clubless option.
    #[test]
    fn the_catalog_describes_the_clubless_flow_of_game_new() {
        let description = tool_catalog()
            .into_iter()
            .find(|(name, _, _)| *name == "game_new")
            .map(|(_, description, _)| description)
            .unwrap();

        assert!(description.contains("seed") && description.contains("clubless"));
    }

    /// Given an agent looking up game_select_team
    /// When the catalog describes the choice
    /// Then it limits the choice to the first club and names both tools for finding another job.
    #[test]
    fn club_selection_help_explains_how_to_find_the_next_job() {
        let (_, description, _) = tool_catalog()
            .into_iter()
            .find(|(name, _, _)| *name == "game_select_team")
            .expect("club selection in the catalog");

        assert!(description.contains("first club"));
        assert!(description.contains("jobs_available"));
        assert!(description.contains("jobs_apply"));
        assert!(description.contains("match_finish"));
    }
}
