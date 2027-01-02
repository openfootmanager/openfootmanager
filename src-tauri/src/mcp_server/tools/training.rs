use super::params::{present_param, require_string_param};
use super::schema::build_schema;
use super::{err_result, CatalogEntry, Registrar};
use crate::mcp_server::context::McpContext;
use crate::mcp_server::result::success;
use crate::mcp_server::tools_impl;
use rmcp::model::CallToolResult;
use std::sync::Arc;

const TRAINING_PLAN_DESCRIPTION: &str =
    "Set team training focus and intensity. On Medium or High, healthy players outside the likely XI \
     with over 85% condition train at High for faster growth and more fatigue, even before one match. \
     Two or more fixtures in the next seven days mean recovery for all. Low keeps sessions light for \
     everyone. Recovery costs no condition.";

fn player_focus_request<R: tauri::Runtime>(
    ctx: Arc<McpContext<R>>,
    args: &Option<serde_json::Map<String, serde_json::Value>>,
) -> CallToolResult {
    // The command distinguishes a clear from a non-text choice. Keep the raw value until then.
    require_string_param(args, "player_id")
        .and_then(|player_id| {
            tools_impl::training::training_set_player_focus(
                ctx,
                player_id,
                present_param(args, "focus"),
            )
            .map_err(|error| err_result(&error))
        })
        .map_or_else(std::convert::identity, success)
}

pub(super) fn register_settings(routes: &mut Registrar) {
    routes.simple(
        "training_get",
        "Current training settings + fitness overview",
        tools_impl::training::training_get,
    );
}

pub(super) fn register_team_plan(routes: &mut Registrar) {
    routes.custom(
        "training_set_focus_intensity",
        TRAINING_PLAN_DESCRIPTION,
        build_schema(
            &[
                (
                    "focus",
                    "string",
                    "Training focus: Physical, Technical, Tactical, Defending, Attacking, Recovery",
                ),
                (
                    "intensity",
                    "string",
                    "Training intensity: Low, Medium, High",
                ),
            ],
            &["focus", "intensity"],
        ),
        |ctx, args| {
            let focus = match require_string_param(args, "focus") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let intensity = match require_string_param(args, "intensity") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::training::training_set_focus_intensity(ctx, focus, intensity) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        },
    );

    routes.custom(
        "training_set_schedule",
        "Set weekly training schedule (Intense/Balanced/Light)",
        build_schema(
            &[(
                "schedule",
                "string",
                "Weekly training schedule: Intense, Balanced, Light",
            )],
            &["schedule"],
        ),
        |ctx, args| {
            let schedule = match require_string_param(args, "schedule") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::training::training_set_schedule(ctx, schedule) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        },
    );
}

pub(super) fn register_players(routes: &mut Registrar) {
    routes.custom(
        "training_set_groups",
        "Set training groups with per-group focus overrides",
        build_schema(
            &[(
                "groups_json",
                "string",
                "JSON array of TrainingGroup objects",
            )],
            &["groups_json"],
        ),
        |ctx, args| {
            let groups_json = match require_string_param(args, "groups_json") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::training::training_set_groups(ctx, groups_json) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        },
    );

    routes.custom(
        "training_set_player_focus",
        "Set individual player training focus",
        build_schema(
            &[
                ("player_id", "string", "Player entity ID"),
                (
                    "focus",
                    "string",
                    "Individual training focus (omit to clear)",
                ),
            ],
            &["player_id"],
        ),
        |ctx, args| Ok(player_focus_request(ctx, args)),
    );
}

pub(super) const CATALOG: &[CatalogEntry] = &[
    ("training_get", "Training settings overview", "Training"),
    (
        "training_set_focus_intensity",
        TRAINING_PLAN_DESCRIPTION,
        "Training",
    ),
    (
        "training_set_schedule",
        "Set weekly training schedule",
        "Training",
    ),
    (
        "training_set_groups",
        "Set training group assignments",
        "Training",
    ),
    (
        "training_set_player_focus",
        "Set individual player training focus",
        "Training",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp_server::tools::tool_catalog;

    /// Given a manager looking up intensity, when help lists the training tool,
    /// then it explains which reserves work harder and how to keep sessions light.
    #[test]
    fn the_catalog_explains_how_low_intensity_spares_the_reserves() {
        let (_, description, _) = tool_catalog()
            .into_iter()
            .find(|(name, _, _)| *name == "training_set_focus_intensity")
            .unwrap();
        assert!(description.contains("outside the likely XI"));
        assert!(description.contains("over 85% condition train at High"));
        assert!(description.contains("Low keeps sessions light for everyone"));
    }

    /// Given an agent request with a numeric focus, when routed, then the stored focus survives without an event.
    #[test]
    fn a_focus_of_the_wrong_type_reaches_the_command_as_supplied() {
        use crate::commands::game::testkit::make_bootstrap_test_game;
        use crate::mcp_server::tools_impl::testkit::McpTestApp;
        use domain::team::TrainingFocus;

        let mut game = make_bootstrap_test_game();
        game.manager.hire("team1".into());
        game.players[0].training_focus = Some(TrainingFocus::Technical);
        let app = McpTestApp::with_game(game);
        let revision = app.game().revision;
        let input = serde_json::json!({"player_id":"team1-player-0", "focus":0})
            .as_object()
            .cloned();
        let result = player_focus_request(app.ctx.clone(), &input);
        assert_eq!(
            result.structured_content.unwrap()["error"]["key"],
            "be.error.unknownTrainingFocus"
        );
        assert_eq!(
            app.game().players[0].training_focus,
            Some(TrainingFocus::Technical)
        );
        assert_eq!(app.game().revision, revision);
        assert_eq!(app.changes_announced(), 0);
    }
}
