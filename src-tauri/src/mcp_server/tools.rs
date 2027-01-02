use std::sync::Arc;

use rmcp::handler::server::tool::ToolRoute;
use rmcp::model::{CallToolResult, Tool};

use crate::mcp_server::context::McpContext;
use crate::mcp_server::result::{success, Failure};
use crate::mcp_server::tools_impl;

/// Type alias for our tool router.
pub type OfmToolRouter = rmcp::handler::server::tool::ToolRouter<Arc<McpContext>>;

// ─── Schema helpers ─────────────────────────────────────────────────────────

/// Default empty input schema for tools with no parameters.
fn empty_input_schema() -> Arc<serde_json::Map<String, serde_json::Value>> {
    Arc::new(
        serde_json::json!({
            "type": "object",
            "properties": {},
            "required": []
        })
        .as_object()
        .expect("JSON schema is always an object")
        .clone(),
    )
}

fn param_schema(
    param_name: &str,
    description: &str,
) -> Arc<serde_json::Map<String, serde_json::Value>> {
    Arc::new(
        serde_json::json!({
            "type": "object",
            "properties": {
                param_name: { "type": "string", "description": description }
            },
            "required": [param_name]
        })
        .as_object()
        .expect("JSON schema is always an object")
        .clone(),
    )
}

/// Schema for tools taking a single `player_id` parameter.
fn player_id_schema() -> Arc<serde_json::Map<String, serde_json::Value>> {
    param_schema("player_id", "Player entity ID")
}

/// Schema for tools taking a single `message_id` parameter.
fn message_id_schema() -> Arc<serde_json::Map<String, serde_json::Value>> {
    param_schema("message_id", "Message entity ID")
}

/// Build a JSON object schema from a list of (name, type, description, required) tuples.
fn build_schema(
    properties: &[(&str, &str, &str)],
    required: &[&str],
) -> Arc<serde_json::Map<String, serde_json::Value>> {
    let mut props = serde_json::Map::new();
    for (name, ty, desc) in properties {
        props.insert(
            name.to_string(),
            serde_json::json!({ "type": ty, "description": desc }),
        );
    }
    let mut schema = serde_json::json!({
        "type": "object",
        "properties": props,
    });
    if !required.is_empty() {
        schema["required"] = required
            .iter()
            .map(|s| serde_json::Value::String(s.to_string()))
            .collect();
    }
    Arc::new(
        schema
            .as_object()
            .expect("JSON schema is always an object")
            .clone(),
    )
}

/// The parameter with which an agent goes past the warnings that stop `time_advance`.
const CONTINUE_ANYWAY: &str = "continue_anyway";

const TRAINING_PLAN_DESCRIPTION: &str =
    "Set team training focus and intensity. On Medium or High, healthy players outside the likely XI \
     with over 85% condition train at High for faster growth and more fatigue, even before one match. \
     Two or more fixtures in the next seven days mean recovery for all. Low keeps sessions light for \
     everyone. Recovery costs no condition.";

fn time_advance_schema() -> Arc<serde_json::Map<String, serde_json::Value>> {
    build_schema(
        &[(
            CONTINUE_ANYWAY,
            "boolean",
            "Optional, default false. True goes past the warnings time_advance refuses on; read them first",
        )],
        &[],
    )
}

fn press_conference_schema() -> Arc<serde_json::Map<String, serde_json::Value>> {
    let description = format!(
        "JSON array of answer objects, one per question, with question_id, response_id, \
         response_text, and optionally player_id. {}",
        crate::mcp_server::formatting::press_answer_choices()
    );
    param_schema("answers_json", &description)
}

const INFO_FIXTURES_DESCRIPTION: &str =
    "Your club's upcoming fixtures and five most recent results \
    across leagues and cups. Each scheduled match lists the competition_id of the competition \
    that holds it and the fixture_id of the match itself. Pass both from today's row to match_start.";
const MATCH_START_DESCRIPTION: &str = "Start a match scheduled for today on the game clock. \
    For your league match or cup tie, copy competition_id and fixture_id from the same row in info_fixtures.";

fn match_start_schema() -> Arc<serde_json::Map<String, serde_json::Value>> {
    let mut schema = (*build_schema(
        &[
            (
                "fixture_index",
                "integer",
                "Index in the current league mirror; unused when stable IDs are supplied",
            ),
            ("mode", "string", "Match mode: live, spectator, or instant"),
            (
                "allows_extra_time",
                "boolean",
                "Compatibility parameter; ignored. The fixture determines extra time.",
            ),
            (
                "competition_id",
                "string",
                "ID of the competition holding the match. Copy it from info_fixtures along with fixture_id.",
            ),
            (
                "fixture_id",
                "string",
                "ID of the match. Copy it from the same info_fixtures row as competition_id.",
            ),
        ],
        &["mode"],
    ))
    .clone();
    schema.insert(
        "anyOf".to_string(),
        serde_json::json!([
            {"required":["fixture_index"]}, {"required":["competition_id", "fixture_id"]}
        ]),
    );
    Arc::new(schema)
}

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

/// Helper to create a simple tool with no parameters.
fn simple_tool(name: &'static str, description: &'static str) -> Tool {
    Tool::new(name, description, empty_input_schema())
}

// ─── Result helpers ─────────────────────────────────────────────────────────

fn err_result(e: &str) -> CallToolResult {
    Failure::from_backend_error(e).into_result()
}

// ─── Parameter extraction helpers ───────────────────────────────────────────

/// Extract a required string parameter. Returns an error result if missing or empty.
fn require_string_param(
    args: &Option<serde_json::Map<String, serde_json::Value>>,
    key: &str,
) -> Result<String, CallToolResult> {
    let text = require_with(args, key, "must be a string", |value| {
        value.as_str().map(str::to_string)
    })?;
    if text.is_empty() {
        return Err(Failure::missing_parameter(key).into_result());
    }
    Ok(text)
}

/// The value under `key` when it is present and not null.
fn present_param<'a>(
    args: &'a Option<serde_json::Map<String, serde_json::Value>>,
    key: &str,
) -> Option<&'a serde_json::Value> {
    args.as_ref()?.get(key).filter(|value| !value.is_null())
}

/// Reads a required parameter: absent or null is missing, and a value `read` rejects is invalid.
fn require_with<T>(
    args: &Option<serde_json::Map<String, serde_json::Value>>,
    key: &str,
    problem: &str,
    read: impl FnOnce(&serde_json::Value) -> Option<T>,
) -> Result<T, CallToolResult> {
    let value =
        present_param(args, key).ok_or_else(|| Failure::missing_parameter(key).into_result())?;
    read(value).ok_or_else(|| Failure::invalid_parameter(key, problem).into_result())
}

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

fn optional_player_ids(
    args: &Option<serde_json::Map<String, serde_json::Value>>,
) -> Result<Option<Vec<String>>, CallToolResult> {
    present_param(args, "player_ids")
        .map(|_| require_string_array_param(args, "player_ids"))
        .transpose()
}

fn match_role_params(
    args: &Option<serde_json::Map<String, serde_json::Value>>,
) -> Result<domain::team::MatchRoles, CallToolResult> {
    Ok(domain::team::MatchRoles {
        captain: optional_text_param(args, "captain")?,
        vice_captain: optional_text_param(args, "vice_captain")?,
        penalty_taker: optional_text_param(args, "penalty_taker")?,
        free_kick_taker: optional_text_param(args, "free_kick_taker")?,
        corner_taker: optional_text_param(args, "corner_taker")?,
    })
}

fn youth_search_params(
    args: &Option<serde_json::Map<String, serde_json::Value>>,
) -> Result<[Option<String>; 3], CallToolResult> {
    Ok([
        optional_text_param(args, "region")?,
        optional_text_param(args, "objective")?,
        optional_text_param(args, "target_position")?,
    ])
}

fn match_minutes(
    args: &Option<serde_json::Map<String, serde_json::Value>>,
) -> Result<u16, CallToolResult> {
    require_with(
        args,
        "minutes",
        "must be a non-negative integer below 65536",
        |value| u16::try_from(value.as_u64()?).ok(),
    )
}

/// `Ok(None)` when the key is absent; an error when it is present but not a non-negative integer.
fn optional_u64_param(
    args: &Option<serde_json::Map<String, serde_json::Value>>,
    key: &str,
) -> Result<Option<u64>, CallToolResult> {
    match args.as_ref().and_then(|a| a.get(key)) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(value) => match (value.as_u64(), value.as_i64()) {
            (Some(seed), _) => Ok(Some(seed)),
            (None, Some(_)) => {
                Err(Failure::invalid_parameter(key, "must not be negative").into_result())
            }
            (None, None) => {
                Err(Failure::invalid_parameter(key, "must be an integer").into_result())
            }
        },
    }
}

/// `Ok(None)` when the key is absent; an error when it is present but not a string.
fn optional_text_param(
    args: &Option<serde_json::Map<String, serde_json::Value>>,
    key: &str,
) -> Result<Option<String>, CallToolResult> {
    match args.as_ref().and_then(|a| a.get(key)) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(Failure::invalid_parameter(key, "must be a string").into_result()),
    }
}

/// `Ok(None)` when the key is absent; an error when it is present but not a year that fits `i32`.
fn optional_year_param(
    args: &Option<serde_json::Map<String, serde_json::Value>>,
    key: &str,
) -> Result<Option<i32>, CallToolResult> {
    match optional_integer_param(args, key)? {
        None => Ok(None),
        Some(year) => i32::try_from(year)
            .map(Some)
            .map_err(|_| Failure::invalid_parameter(key, "is out of range").into_result()),
    }
}

/// `Ok(None)` when the key is absent; an error when it is present but not an integer.
fn optional_integer_param(
    args: &Option<serde_json::Map<String, serde_json::Value>>,
    key: &str,
) -> Result<Option<i64>, CallToolResult> {
    match args.as_ref().and_then(|a| a.get(key)) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(value) => value
            .as_i64()
            .map(Some)
            .ok_or_else(|| Failure::invalid_parameter(key, "must be an integer").into_result()),
    }
}

/// `false` when the key is absent or null; an error when it is anything else but a boolean.
fn optional_flag_param(
    args: &Option<serde_json::Map<String, serde_json::Value>>,
    key: &str,
) -> Result<bool, CallToolResult> {
    Ok(optional_bool_param(args, key)?.unwrap_or(false))
}

fn optional_u32_param(
    args: &Option<serde_json::Map<String, serde_json::Value>>,
    key: &str,
) -> Result<Option<u32>, CallToolResult> {
    present_param(args, key)
        .map(|_| require_u32_param(args, key))
        .transpose()
}

fn optional_bool_param(
    args: &Option<serde_json::Map<String, serde_json::Value>>,
    key: &str,
) -> Result<Option<bool>, CallToolResult> {
    present_param(args, key)
        .map(|_| require_bool_param(args, key))
        .transpose()
}

/// Extract a required u64 parameter. Returns an error result if missing.
fn require_u64_param(
    args: &Option<serde_json::Map<String, serde_json::Value>>,
    key: &str,
) -> Result<u64, CallToolResult> {
    require_with(args, key, "must be a non-negative integer", |value| {
        value.as_u64()
    })
}

/// Extract a required u32 parameter. Returns an error result if missing or out of range.
fn require_u32_param(
    args: &Option<serde_json::Map<String, serde_json::Value>>,
    key: &str,
) -> Result<u32, CallToolResult> {
    require_with(
        args,
        key,
        "must be a non-negative integer below 2^32",
        |value| value.as_u64().and_then(|n| u32::try_from(n).ok()),
    )
}

/// Extract a required signed integer. Wage-envelope deltas may be negative.
fn require_i64_param(
    args: &Option<serde_json::Map<String, serde_json::Value>>,
    key: &str,
) -> Result<i64, CallToolResult> {
    require_with(args, key, "must be an integer", |value| value.as_i64())
}

fn match_start_fixture_index(
    args: &Option<serde_json::Map<String, serde_json::Value>>,
) -> Result<u32, CallToolResult> {
    let index_is_supplied = args
        .as_ref()
        .is_some_and(|args| args.contains_key("fixture_index"));
    let competition = optional_text_param(args, "competition_id")?;
    let fixture = optional_text_param(args, "fixture_id")?;
    let has_identity = competition.is_some() && fixture.is_some();
    if !index_is_supplied && has_identity {
        // The application resolves the index from the exact identity under the game lock.
        Ok(0)
    } else {
        require_u32_param(args, "fixture_index")
    }
}

/// Extract a required array of strings. Returns an error result if missing, if it is not an
/// array, or if any entry is not a string; nothing is dropped quietly.
fn require_string_array_param(
    args: &Option<serde_json::Map<String, serde_json::Value>>,
    key: &str,
) -> Result<Vec<String>, CallToolResult> {
    require_with(args, key, "must be an array of strings", |value| {
        value
            .as_array()?
            .iter()
            .map(|entry| entry.as_str().map(str::to_string))
            .collect()
    })
}

/// Extract a required bool parameter. Returns an error result if missing.
fn require_bool_param(
    args: &Option<serde_json::Map<String, serde_json::Value>>,
    key: &str,
) -> Result<bool, CallToolResult> {
    require_with(args, key, "must be a boolean", |value| value.as_bool())
}

/// A tool answers in one go, never with a task to poll for later.
async fn complete(
    call: impl std::future::Future<Output = Result<rmcp::model::CallToolResult, rmcp::ErrorData>>,
) -> Result<rmcp::model::CallToolResponse, rmcp::ErrorData> {
    call.await.map(Into::into)
}

// ─── Tool router builder ────────────────────────────────────────────────────
//
// ⚠️  When adding a new tool here, also add it to tool_catalog() below and
//     to docs/MCP_SERVER.md. See the checklist at tool_catalog().

const GAME_NEW_DESCRIPTION: &str =
    "Create a manager and load a world from world_source or generate one with an optional seed, start_year, start_phase and history_depth_years. The last three seasons before the career are played match by match, which takes a while; history_depth_years 0 skips them. Set team_id to start and save at a club. A new manager starts clubless without team_id. Use game_select_team to choose the first club.";
const GAME_LIST_SAVES_DESCRIPTION: &str =
    "List all saved games with manager name, last-played date, and in-game progress";
const GAME_SELECT_TEAM_DESCRIPTION: &str =
    "Choose a club and save the career. This works only for your first club. After leaving a club, use jobs_available to find vacancies and jobs_apply to apply. If a match is open, call match_finish first.";
const GAME_PREVIEW_TEAM_DESCRIPTION: &str =
    "What a club's board would ask of you this season (a league place or the points that go with it, the wage budget) if you began the career there. This works only for your first club, before game_select_team.";
const JOBS_APPLY_DESCRIPTION: &str =
    "Apply for a job. Employed managers can only move to better clubs. If a match is open, call match_finish first.";
const INBOX_RESOLVE_ACTION_DESCRIPTION: &str =
    "Answer a message using message_id, action_id and, for a choice, option_id from inbox_get_messages. During a match you can decline a job or answer other messages. Call match_finish before accepting a job.";

/// Build the tool router, omitting any tools whose names appear in `disabled`.
pub fn build_tool_router(context: &Arc<McpContext>, disabled: &[String]) -> OfmToolRouter {
    let mut router = OfmToolRouter::new();

    // ─── Macros for concise tool registration ───────────────────────────────
    //
    // `real_tool!`   — no-param tools: just name, desc, impl function
    // `id_tool!`     — single required string ID param (player_id, message_id, etc.)
    // `custom_tool!` — custom schema + custom extraction body

    macro_rules! real_tool {
        ($name:expr, $desc:expr, $fn:path) => {
            if !disabled.contains(&$name.to_string()) {
                let ctx = context.clone();
                router.add_route(ToolRoute::new_dyn(
                    simple_tool($name, $desc),
                    move |_context| {
                        let ctx = ctx.clone();
                        Box::pin(complete(async move {
                            match $fn(ctx) {
                                Ok(value) => Ok(success(value)),
                                Err(e) => Ok(err_result(&e)),
                            }
                        }))
                    },
                ));
            }
        };
    }

    /// Register a tool that takes a single required string parameter.
    /// The schema key and the impl function's second parameter name must match.
    macro_rules! id_tool {
        ($name:expr, $desc:expr, $schema:expr, $param_key:ident, $fn:path) => {
            if !disabled.contains(&$name.to_string()) {
                let ctx = context.clone();
                router.add_route(ToolRoute::new_dyn(
                    Tool::new($name, $desc, $schema),
                    move |tool_context| {
                        let ctx = ctx.clone();
                        Box::pin(complete(async move {
                            let $param_key = match require_string_param(
                                &tool_context.arguments,
                                stringify!($param_key),
                            ) {
                                Ok(v) => v,
                                Err(e) => return Ok(e),
                            };
                            match $fn(ctx, $param_key) {
                                Ok(value) => Ok(success(value)),
                                Err(e) => Ok(err_result(&e)),
                            }
                        }))
                    },
                ));
            }
        };
    }

    /// Register a tool with a custom schema and custom param extraction body.
    /// The `$body` closure receives `ctx: Arc<McpContext>` and `args` (the cloned tool arguments).
    macro_rules! custom_tool {
        ($name:expr, $desc:expr, $schema:expr, $ctx:ident, $args:ident, $body:expr) => {
            if !disabled.contains(&$name.to_string()) {
                let ctx_clone = context.clone();
                router.add_route(ToolRoute::new_dyn(
                    Tool::new($name, $desc, $schema),
                    move |tool_context| {
                        let $ctx = ctx_clone.clone();
                        let $args = tool_context.arguments.clone();
                        Box::pin(complete(async move {
                            let $args = &$args;
                            $body
                        }))
                    },
                ));
            }
        };
    }

    // ─── Phase 1: ping ──────────────────────────────────────────────────────

    if !disabled.contains(&"ping".to_string()) {
        router.add_route(ToolRoute::new_dyn(
            simple_tool("ping", "Check if the MCP server is alive and responding"),
            |_context| Box::pin(complete(async { Ok(success(tools_impl::help::ping())) })),
        ));
    }

    // ─── Phase 2: Information tools (no params) ─────────────────────────────

    real_tool!(
        "game_is_finished",
        "Check if the season/game is complete",
        tools_impl::info::game_is_finished
    );
    real_tool!(
        "info_game_summary",
        "High-level game overview: date, position, finances, next match",
        tools_impl::info::info_game_summary
    );
    real_tool!(
        "info_fixtures",
        INFO_FIXTURES_DESCRIPTION,
        tools_impl::info::info_fixtures
    );
    real_tool!(
        "info_finances",
        "Financial overview + ledger",
        tools_impl::info::info_finances
    );
    real_tool!(
        "info_news",
        "Recent news articles (headline and body)",
        tools_impl::info::info_news
    );
    real_tool!(
        "info_season_context",
        "Season phase and transfer window status",
        tools_impl::info::info_season_context
    );
    real_tool!(
        "info_match_preview",
        "Preview of next match (opponent, form, squad overview)",
        tools_impl::info::info_match_preview
    );
    real_tool!(
        "training_get",
        "Current training settings + fitness overview",
        tools_impl::training::training_get
    );
    real_tool!(
        "squad_get",
        "Squad overview with player IDs, stats, and formation",
        tools_impl::squad::squad_get
    );
    real_tool!(
        "inbox_mark_all_read",
        "Mark all messages as read",
        tools_impl::inbox::inbox_mark_all_read
    );
    real_tool!(
        "inbox_clear_old",
        "Clear old messages",
        tools_impl::inbox::inbox_clear_old
    );
    real_tool!(
        "staff_get",
        "List all staff (your team + available)",
        tools_impl::club::staff_get
    );
    real_tool!(
        "season_check_complete",
        "Check if season is finished",
        tools_impl::season::season_check_complete
    );
    real_tool!(
        "game_save",
        "Persist current game",
        tools_impl::game::game_save
    );
    custom_tool!(
        "time_advance",
        "Advance one day (match forced to delegate mode). Includes round summary on match days. Refuses while a warning stands and lists the warnings: resolve them, or set continue_anyway to go past them",
        time_advance_schema(),
        ctx,
        args,
        {
            let continue_anyway = match optional_flag_param(args, CONTINUE_ANYWAY) {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::time::time_advance(ctx, continue_anyway) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );
    real_tool!(
        "squad_auto_set_pieces",
        "Auto-assign best set-piece takers",
        tools_impl::squad::squad_auto_set_pieces
    );
    real_tool!(
        "season_advance",
        "Roll over a completed season, returning its summary and any dismissal. Refuses incomplete seasons; use time_advance for one day",
        tools_impl::season::season_advance
    );
    real_tool!(
        "time_skip_to_match_day",
        "Fast-forward to next fixture",
        tools_impl::time::time_skip_to_match_day
    );
    real_tool!(
        "time_check_blockers",
        "Check if anything blocks time advancement",
        tools_impl::time::time_check_blockers
    );
    real_tool!(
        "club_request_board_support",
        "Request board financial support",
        tools_impl::club::club_request_board_support
    );
    real_tool!(
        "club_request_marketing",
        "Request marketing campaign",
        tools_impl::club::club_request_marketing
    );
    real_tool!(
        "club_request_sponsor_pitch",
        "Request sponsor pitch",
        tools_impl::club::club_request_sponsor_pitch
    );
    custom_tool!(
        "club_reallocate_board_envelopes",
        "Move weekly wage permission against the transfer limit without posting cash. Positive wage_delta_weekly raises the wage cap and cuts the transfer limit by 52× that amount.",
        build_schema(
            &[(
                "wage_delta_weekly",
                "integer",
                "Weekly wage-cap change in euros (negative returns permission to transfers)"
            )],
            &["wage_delta_weekly"]
        ),
        ctx,
        args,
        {
            let wage_delta_weekly = match require_i64_param(args, "wage_delta_weekly") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::club::club_reallocate_board_envelopes(ctx, wage_delta_weekly) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );
    real_tool!(
        "scout_get_reports",
        "Get completed scout reports",
        tools_impl::scouting::scout_get_reports
    );
    real_tool!(
        "season_board_expectation",
        "The board's target for your league season and where you stand against it",
        tools_impl::season::season_board_expectation
    );
    real_tool!(
        "season_get_awards",
        "Get end-of-season awards",
        tools_impl::season::season_get_awards
    );
    custom_tool!(
        "season_get_league_awards",
        "Get the award winners recorded for one league's finished season",
        build_schema(
            &[
                (
                    "competition_id",
                    "string",
                    "The league's id. An id with no awards that season is answered with the ids that have some"
                ),
                (
                    "season",
                    "integer",
                    "The league's own season, as recorded when it finished"
                )
            ],
            &["competition_id", "season"]
        ),
        ctx,
        args,
        {
            let competition_id = match require_string_param(args, "competition_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let season = match require_u32_param(args, "season") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::season::season_get_league_awards(ctx, competition_id, season) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );
    real_tool!("jobs_available", "List available job openings, each with what its board would ask of you. Employed managers see only clubs that are a step up in reputation.", tools_impl::season::jobs_available);
    real_tool!(
        "game_exit",
        "Save and return to menu",
        tools_impl::game::game_exit
    );

    // ─── Phase 3: Single-ID-param tools ─────────────────────────────────────

    id_tool!(
        "info_player_profile",
        "Player card and your club's resumed transfer feedback (offer ID, round, mood, tension and patience). Player details depend on what your club knows: your own players in full, a rival in your division by rating and attributes, a scouted player as the scout reported him, anyone else by identity only",
        player_id_schema(),
        player_id,
        tools_impl::info::info_player_profile
    );
    id_tool!(
        "info_player_stats",
        "Season + career stats for a player",
        player_id_schema(),
        player_id,
        tools_impl::info::info_player_stats
    );
    id_tool!(
        "inbox_mark_read",
        "Mark a message as read",
        message_id_schema(),
        message_id,
        tools_impl::inbox::inbox_mark_read
    );
    id_tool!(
        "inbox_delete",
        "Delete a message",
        message_id_schema(),
        message_id,
        tools_impl::inbox::inbox_delete
    );
    id_tool!(
        "transfer_toggle_listed",
        "Toggle player transfer-listed status",
        player_id_schema(),
        player_id,
        tools_impl::transfers::transfer_toggle_listed
    );
    id_tool!(
        "transfer_toggle_loan",
        "Toggle player loan-listed status",
        player_id_schema(),
        player_id,
        tools_impl::transfers::transfer_toggle_loan
    );
    id_tool!(
        "contract_clear_exit_intent",
        "Remove exit intent from contract",
        player_id_schema(),
        player_id,
        tools_impl::contracts::contract_clear_exit_intent
    );
    id_tool!(
        "contract_preview_termination",
        "Preview cost of terminating contract",
        player_id_schema(),
        player_id,
        tools_impl::contracts::contract_preview_termination
    );
    id_tool!(
        "contract_terminate",
        "Terminate contract immediately",
        player_id_schema(),
        player_id,
        tools_impl::contracts::contract_terminate
    );
    id_tool!(
        "staff_hire",
        "Hire an unattached staff member",
        staff_id_schema(),
        staff_id,
        tools_impl::club::staff_hire
    );
    id_tool!(
        "staff_release",
        "Release a staff member",
        staff_id_schema(),
        staff_id,
        tools_impl::club::staff_release
    );
    id_tool!(
        "game_preview_team",
        GAME_PREVIEW_TEAM_DESCRIPTION,
        team_id_schema(),
        team_id,
        tools_impl::game::game_preview_team
    );
    id_tool!(
        "game_select_team",
        GAME_SELECT_TEAM_DESCRIPTION,
        team_id_schema(),
        team_id,
        tools_impl::game::game_select_team
    );
    id_tool!(
        "game_load_save",
        "Load an existing save",
        save_id_schema(),
        save_id,
        tools_impl::game::game_load_save
    );
    id_tool!(
        "jobs_apply",
        JOBS_APPLY_DESCRIPTION,
        team_id_schema(),
        team_id,
        tools_impl::season::jobs_apply
    );
    id_tool!(
        "scout_youth_cancel",
        "Cancel youth scouting",
        assignment_id_schema(),
        assignment_id,
        tools_impl::scouting::scout_youth_cancel
    );

    // Invalid arguments already carry a structured refusal for the caller.
    macro_rules! parameter {
        ($read:expr) => {
            match $read {
                Ok(value) => value,
                Err(e) => return Ok(e),
            }
        };
    }

    // ─── Phase 4: Custom-schema tools ───────────────────────────────────────

    // squad_set_formation
    custom_tool!(
        "squad_set_formation",
        "Change formation (also reassigns outfield positions by defending ability)",
        build_schema(
            &[(
                "formation",
                "string",
                "Formation string (e.g. 4-4-2, 4-3-3, 3-5-2)"
            )],
            &["formation"]
        ),
        ctx,
        args,
        {
            let formation = match require_string_param(args, "formation") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::squad::squad_set_formation(ctx, formation) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // squad_set_starting_xi
    custom_tool!(
        "squad_set_starting_xi",
        "Set starting eleven by player IDs (11 different eligible players of your club; refused otherwise, nothing saved)",
        build_schema(
            &[(
                "player_ids",
                "array",
                "Ordered list of 11 different player IDs of your club who are match-day eligible (all of them if the club has fewer than 11 to field)"
            )],
            &["player_ids"]
        ),
        ctx,
        args,
        {
            let pids = parameter!(require_string_array_param(args, "player_ids"));
            match tools_impl::squad::squad_set_starting_xi(ctx, pids) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // squad_set_play_style
    custom_tool!(
        "squad_set_play_style",
        "Change play style",
        build_schema(
            &[(
                "play_style",
                "string",
                "Play style: Attacking, Defensive, Possession, Counter, HighPress, Balanced"
            )],
            &["play_style"]
        ),
        ctx,
        args,
        {
            let style = match require_string_param(args, "play_style") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::squad::squad_set_play_style(ctx, style) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // squad_set_match_roles
    custom_tool!(
        "squad_set_match_roles",
        "Set captain and set-piece takers by player ID",
        build_schema(
            &[
                ("captain", "string", "Player ID for captain"),
                ("vice_captain", "string", "Player ID for vice captain"),
                ("penalty_taker", "string", "Player ID for penalty taker"),
                ("free_kick_taker", "string", "Player ID for free kick taker"),
                ("corner_taker", "string", "Player ID for corner taker"),
            ],
            &[]
        ),
        ctx,
        args,
        {
            let roles = parameter!(match_role_params(args));
            match tools_impl::squad::squad_set_match_roles(ctx, roles) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // squad_set_player_role
    custom_tool!(
        "squad_set_player_role",
        "Set player squad role (Senior/Youth)",
        build_schema(
            &[
                ("player_id", "string", "Player entity ID"),
                ("squad_role", "string", "Squad role: Senior or Youth")
            ],
            &["player_id", "squad_role"]
        ),
        ctx,
        args,
        {
            let pid = match require_string_param(args, "player_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let role = match require_string_param(args, "squad_role") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::squad::squad_set_player_role(ctx, pid, role) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // training_set_focus_intensity
    custom_tool!(
        "training_set_focus_intensity",
        TRAINING_PLAN_DESCRIPTION,
        build_schema(
            &[
                (
                    "focus",
                    "string",
                    "Training focus: Physical, Technical, Tactical, Defending, Attacking, Recovery"
                ),
                (
                    "intensity",
                    "string",
                    "Training intensity: Low, Medium, High"
                ),
            ],
            &["focus", "intensity"]
        ),
        ctx,
        args,
        {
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
        }
    );

    // training_set_schedule
    custom_tool!(
        "training_set_schedule",
        "Set weekly training schedule (Intense/Balanced/Light)",
        build_schema(
            &[(
                "schedule",
                "string",
                "Weekly training schedule: Intense, Balanced, Light"
            )],
            &["schedule"]
        ),
        ctx,
        args,
        {
            let schedule = match require_string_param(args, "schedule") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::training::training_set_schedule(ctx, schedule) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // training_set_groups
    custom_tool!(
        "training_set_groups",
        "Set training groups with per-group focus overrides",
        build_schema(
            &[(
                "groups_json",
                "string",
                "JSON array of TrainingGroup objects"
            )],
            &["groups_json"]
        ),
        ctx,
        args,
        {
            let groups_json = match require_string_param(args, "groups_json") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::training::training_set_groups(ctx, groups_json) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // training_set_player_focus
    custom_tool!(
        "training_set_player_focus",
        "Set individual player training focus",
        build_schema(
            &[
                ("player_id", "string", "Player entity ID"),
                (
                    "focus",
                    "string",
                    "Individual training focus (omit to clear)"
                )
            ],
            &["player_id"]
        ),
        ctx,
        args,
        Ok(player_focus_request(ctx, args))
    );

    // transfer_make_bid
    custom_tool!(
        "transfer_make_bid",
        "Make a transfer bid; includes negotiation feedback",
        build_schema(
            &[
                ("player_id", "string", "Player entity ID to bid on"),
                ("fee", "integer", "Transfer fee amount")
            ],
            &["player_id", "fee"]
        ),
        ctx,
        args,
        {
            let pid = match require_string_param(args, "player_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let fee = match require_u64_param(args, "fee") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::transfers::transfer_make_bid(ctx, pid, fee) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // transfer_preview_bid
    custom_tool!(
        "transfer_preview_bid",
        "Preview financial impact of a transfer bid",
        build_schema(
            &[
                ("player_id", "string", "Player entity ID"),
                ("fee", "integer", "Proposed transfer fee")
            ],
            &["player_id", "fee"]
        ),
        ctx,
        args,
        {
            let pid = match require_string_param(args, "player_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let fee = match require_u64_param(args, "fee") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::transfers::transfer_preview_bid(ctx, pid, fee) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // transfer_respond_to_offer
    custom_tool!(
        "transfer_respond_to_offer",
        "Accept/reject an incoming offer",
        build_schema(
            &[
                ("player_id", "string", "Player entity ID"),
                ("offer_id", "string", "Offer ID to respond to"),
                ("accept", "boolean", "True to accept, false to reject"),
            ],
            &["player_id", "offer_id", "accept"]
        ),
        ctx,
        args,
        {
            let pid = match require_string_param(args, "player_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let oid = match require_string_param(args, "offer_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let accept = match require_bool_param(args, "accept") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::transfers::transfer_respond_to_offer(ctx, pid, oid, accept) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // transfer_counter_offer
    custom_tool!(
        "transfer_counter_offer",
        "Counter an incoming transfer offer",
        build_schema(
            &[
                ("player_id", "string", "Player entity ID"),
                ("offer_id", "string", "Offer ID to counter"),
                ("requested_fee", "integer", "Counter-offer fee amount"),
            ],
            &["player_id", "offer_id", "requested_fee"]
        ),
        ctx,
        args,
        {
            let pid = match require_string_param(args, "player_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let oid = match require_string_param(args, "offer_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let fee = match require_u64_param(args, "requested_fee") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::transfers::transfer_counter_offer(ctx, pid, oid, fee) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // transfer_market_browse
    custom_tool!(
        "transfer_market_browse",
        "Browse the transfer/loan market with optional filters; a player shows only the rating and wage your club may see",
        build_schema(
            &[
                ("position", "string", "Filter by position (e.g. GK, CB, ST)"),
                ("max_price", "integer", "Max annual wage (52 x the weekly wage your club may see; a player whose wage is hidden never matches)"),
                (
                    "listed_only",
                    "boolean",
                    "Only show transfer/loan listed players"
                ),
            ],
            &[]
        ),
        ctx,
        args,
        {
            let pos = parameter!(optional_text_param(args, "position"));
            let max_price = parameter!(optional_u64_param(args, "max_price"));
            let listed_only = parameter!(optional_bool_param(args, "listed_only"));
            match tools_impl::transfers::transfer_market_browse(ctx, pos, max_price, listed_only) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // transfer_free_agent_offer
    custom_tool!(
        "transfer_free_agent_offer",
        "Offer contract to a free agent",
        build_schema(
            &[
                ("player_id", "string", "Player entity ID"),
                ("weekly_wage", "integer", "Offered weekly wage"),
                ("contract_years", "integer", "Contract length in years"),
            ],
            &["player_id", "weekly_wage", "contract_years"]
        ),
        ctx,
        args,
        {
            let pid = match require_string_param(args, "player_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let wage = match require_u32_param(args, "weekly_wage") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let years = match require_u32_param(args, "contract_years") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::transfers::transfer_free_agent_offer(ctx, pid, wage, years) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // transfer_free_agent_preview
    custom_tool!(
        "transfer_free_agent_preview",
        "Preview free agent contract financial impact",
        build_schema(
            &[
                ("player_id", "string", "Player entity ID"),
                ("weekly_wage", "integer", "Proposed weekly wage")
            ],
            &["player_id", "weekly_wage"]
        ),
        ctx,
        args,
        {
            let pid = match require_string_param(args, "player_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let wage = match require_u32_param(args, "weekly_wage") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::transfers::transfer_free_agent_preview(ctx, pid, wage) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // contract_propose_renewal
    custom_tool!(
        "contract_propose_renewal",
        "Propose contract renewal; includes negotiation feedback",
        build_schema(
            &[
                ("player_id", "string", "Player entity ID"),
                ("weekly_wage", "integer", "Proposed weekly wage"),
                (
                    "contract_years",
                    "integer",
                    "Proposed contract length in years"
                ),
            ],
            &["player_id", "weekly_wage", "contract_years"]
        ),
        ctx,
        args,
        {
            let pid = match require_string_param(args, "player_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let wage = match require_u32_param(args, "weekly_wage") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let years = match require_u32_param(args, "contract_years") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::contracts::contract_propose_renewal(ctx, pid, wage, years) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // contract_delegate_renewals
    custom_tool!(
        "contract_delegate_renewals",
        "Delegate contract renewals to assistant",
        build_schema(
            &[
                (
                    "player_ids",
                    "array",
                    "Player IDs to renew (omit for all expiring)"
                ),
                (
                    "max_wage_increase_pct",
                    "integer",
                    "Max wage increase percentage"
                ),
                ("max_contract_years", "integer", "Max contract years"),
            ],
            &["max_wage_increase_pct", "max_contract_years"]
        ),
        ctx,
        args,
        {
            let pids = parameter!(optional_player_ids(args));
            let max_pct = match require_u32_param(args, "max_wage_increase_pct") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let max_years = match require_u32_param(args, "max_contract_years") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::contracts::contract_delegate_renewals(ctx, pids, max_pct, max_years) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // contract_preview_renewal
    custom_tool!(
        "contract_preview_renewal",
        "Preview renewal financial impact",
        build_schema(
            &[
                ("player_id", "string", "Player entity ID"),
                ("weekly_wage", "integer", "Proposed weekly wage")
            ],
            &["player_id", "weekly_wage"]
        ),
        ctx,
        args,
        {
            let pid = match require_string_param(args, "player_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let wage = match require_u32_param(args, "weekly_wage") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::contracts::contract_preview_renewal(ctx, pid, wage) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // contract_set_exit_intent
    custom_tool!(
        "contract_set_exit_intent",
        "Mark contract to let expire",
        build_schema(
            &[
                ("player_id", "string", "Player entity ID"),
                ("reason", "string", "Optional reason for exit intent")
            ],
            &["player_id"]
        ),
        ctx,
        args,
        {
            let pid = match require_string_param(args, "player_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let reason = parameter!(optional_text_param(args, "reason"));
            match tools_impl::contracts::contract_set_exit_intent(ctx, pid, reason) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // inbox_get_messages
    custom_tool!(
        "inbox_get_messages",
        "Get messages in words (subject, body, sender), filterable by category and read status. Each message lists its actions with the action and option ids inbox_resolve_action takes",
        build_schema(
            &[
                ("category", "string", "Filter by message category"),
                ("unread_only", "boolean", "Show only unread messages")
            ],
            &[]
        ),
        ctx,
        args,
        {
            let category = parameter!(optional_text_param(args, "category"));
            let unread_only = parameter!(optional_bool_param(args, "unread_only"));
            match tools_impl::inbox::inbox_get_messages(ctx, category, unread_only) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // inbox_get_archived
    custom_tool!(
        "inbox_get_archived",
        "Get archived messages (read mail older than 180 days), newest first, one page at a time",
        build_schema(
            &[
                (
                    "before_date",
                    "string",
                    "Continue after this date (from the previous page)"
                ),
                (
                    "before_id",
                    "string",
                    "Continue after this message id (from the previous page)"
                ),
                (
                    "limit",
                    "integer",
                    "Messages per page (default 50, at most 200)"
                )
            ],
            &[]
        ),
        ctx,
        args,
        {
            let before_date = parameter!(optional_text_param(args, "before_date"));
            let before_id = parameter!(optional_text_param(args, "before_id"));
            let limit = parameter!(optional_u64_param(args, "limit"));
            match tools_impl::inbox::inbox_get_archived(ctx, before_date, before_id, limit) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // inbox_resolve_action
    custom_tool!(
        "inbox_resolve_action",
        INBOX_RESOLVE_ACTION_DESCRIPTION,
        build_schema(
            &[
                ("message_id", "string", "Message ID"),
                ("action_id", "string", "Action ID within the message"),
                ("option_id", "string", "Option ID (if action has choices)"),
            ],
            &["message_id", "action_id"]
        ),
        ctx,
        args,
        {
            let mid = match require_string_param(args, "message_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let aid = match require_string_param(args, "action_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let oid = parameter!(optional_text_param(args, "option_id"));
            match tools_impl::inbox::inbox_resolve_action(ctx, mid, aid, oid) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // club_upgrade_facility
    custom_tool!(
        "club_upgrade_facility",
        "Upgrade a facility level",
        build_schema(
            &[("facility", "string", "Facility name to upgrade")],
            &["facility"]
        ),
        ctx,
        args,
        {
            let facility = match require_string_param(args, "facility") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::club::club_upgrade_facility(ctx, facility) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // help_find_tool
    custom_tool!(
        "help_find_tool",
        "Search tools by keyword or description",
        build_schema(&[("query", "string", "Search keyword")], &["query"]),
        ctx,
        args,
        {
            let query = match require_string_param(args, "query") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            Ok(success(tools_impl::help::help_find_tool(
                &ctx.config,
                query,
            )))
        }
    );

    // help_list_categories
    if !disabled.contains(&"help_list_categories".to_string()) {
        let categories = tools_impl::help::help_list_categories(&context.config);
        router.add_route(ToolRoute::new_dyn(
            simple_tool(
                "help_list_categories",
                "List all tool categories with counts",
            ),
            move |_tool_context| {
                let categories = categories.clone();
                Box::pin(complete(async move { Ok(success(categories)) }))
            },
        ));
    }

    // info_player_match_history
    custom_tool!(
        "info_player_match_history",
        "Match-by-match stats for a player",
        build_schema(
            &[
                ("player_id", "string", "Player entity ID"),
                ("limit", "integer", "Max matches to return")
            ],
            &["player_id"]
        ),
        ctx,
        args,
        {
            let pid = match require_string_param(args, "player_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let limit = parameter!(optional_u64_param(args, "limit")).map(|n| n as usize);
            match tools_impl::info::info_player_match_history(ctx, pid, limit) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // info_team_profile
    id_tool!(
        "info_team_profile",
        "Detailed team view (squad, form, finances)",
        team_id_schema(),
        team_id,
        tools_impl::info::info_team_profile
    );

    // info_team_stats
    id_tool!(
        "info_team_stats",
        "Season stats for a team",
        team_id_schema(),
        team_id,
        tools_impl::info::info_team_stats
    );

    // info_team_match_history
    custom_tool!(
        "info_team_match_history",
        "Match-by-match stats for a team",
        build_schema(
            &[
                ("team_id", "string", "Team entity ID"),
                ("limit", "integer", "Max matches to return")
            ],
            &["team_id"]
        ),
        ctx,
        args,
        {
            let tid = match require_string_param(args, "team_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let limit = parameter!(optional_u64_param(args, "limit")).map(|n| n as usize);
            match tools_impl::info::info_team_match_history(ctx, tid, limit) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // info_standings
    custom_tool!(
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
        ctx,
        args,
        {
            let competition_id = parameter!(optional_text_param(args, "competition_id"));
            match tools_impl::info::info_standings(ctx, competition_id) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // info_finance_snapshot
    custom_tool!(
        "info_finance_snapshot",
        "Detailed financial snapshot",
        build_schema(
            &[(
                "team_id",
                "string",
                "Your own club's ID (omit it; other clubs' finances are not public)"
            )],
            &[]
        ),
        ctx,
        args,
        {
            let tid = parameter!(optional_text_param(args, "team_id"));
            match tools_impl::info::info_finance_snapshot(ctx, tid) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // scout_send
    custom_tool!(
        "scout_send",
        "Send scout to report on a player",
        build_schema(
            &[
                ("scout_id", "string", "Staff member ID to send"),
                ("player_id", "string", "Player ID to scout")
            ],
            &["scout_id", "player_id"]
        ),
        ctx,
        args,
        {
            let sid = match require_string_param(args, "scout_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let pid = match require_string_param(args, "player_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::scouting::scout_send(ctx, sid, pid) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // scout_youth_start
    custom_tool!(
        "scout_youth_start",
        "Start youth scouting assignment",
        build_schema(
            &[
                ("scout_id", "string", "Staff member ID"),
                (
                    "region",
                    "string",
                    "Scouting region: Domestic or International"
                ),
                (
                    "objective",
                    "string",
                    "Scouting objective: Balanced, HighPotential, ReadySoon"
                ),
                (
                    "target_position",
                    "string",
                    "Target position (GK, DF, MF, FW)"
                ),
            ],
            &["scout_id"]
        ),
        ctx,
        args,
        {
            let sid = match require_string_param(args, "scout_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let [region, objective, target_position] = parameter!(youth_search_params(args));
            match tools_impl::scouting::scout_youth_start(
                ctx,
                sid,
                region,
                objective,
                target_position,
            ) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // scout_youth_reassign
    custom_tool!(
        "scout_youth_reassign",
        "Reassign youth scouting parameters",
        build_schema(
            &[
                ("assignment_id", "string", "Assignment ID"),
                ("scout_id", "string", "New staff member ID")
            ],
            &["assignment_id", "scout_id"]
        ),
        ctx,
        args,
        {
            let aid = match require_string_param(args, "assignment_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let sid = match require_string_param(args, "scout_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::scouting::scout_youth_reassign(ctx, aid, sid) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // game_new
    custom_tool!(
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
        ctx,
        args,
        {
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

    // game_export_world — export path is server-controlled for security
    if !disabled.contains(&"game_export_world".to_string()) {
        let ctx = context.clone();
        router.add_route(ToolRoute::new_dyn(
            Tool::new(
                "game_export_world",
                "Export world to JSON (saved in app data directory with auto-generated filename)",
                empty_input_schema(),
            ),
            move |_tool_context| {
                let ctx = ctx.clone();
                Box::pin(complete(async move {
                    match tools_impl::game::game_export_world_safe(ctx) {
                        Ok(value) => Ok(success(value)),
                        Err(e) => Ok(err_result(&e)),
                    }
                }))
            },
        ));
    }

    // ─── New tools: game state, saves, worlds ────────────────────────────────

    // info_game_state — raw JSON game state dump (hidden in competition mode, see
    // McpMode::disabled_tools)
    real_tool!(
        "info_game_state",
        "Full game state as JSON (useful for programmatic access; other clubs' match reports are left out, see info_match_report; not available in competition mode)",
        tools_impl::info::info_game_state
    );

    // info_match_report — the reports info_game_state leaves out (hidden in competition mode with it)
    custom_tool!(
        "info_match_report",
        INFO_MATCH_REPORT_DESCRIPTION,
        info_match_report_schema(),
        ctx,
        args,
        {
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
        }
    );

    // dev_full_game_state — the same dump for the end-to-end harness: only registered with
    // --dev-full-state, never in competition mode (McpConfig::hidden_tools, parse_mcp_config)
    real_tool!(
        "dev_full_game_state",
        "Test infrastructure: the whole game as JSON, every club's players at their exact ratings. Only with --dev-full-state, never in competition mode",
        tools_impl::info::dev_full_game_state
    );

    // game_list_saves
    real_tool!(
        "game_list_saves",
        GAME_LIST_SAVES_DESCRIPTION,
        tools_impl::game::game_list_saves
    );

    // game_delete_save
    id_tool!(
        "game_delete_save",
        "Permanently delete a saved game and the copies kept from before it was upgraded",
        save_id_schema(),
        save_id,
        tools_impl::game::game_delete_save
    );

    // game_list_world_databases
    real_tool!(
        "game_list_world_databases",
        "List available world databases (built-in random + user JSON files)",
        tools_impl::game::game_list_world_databases
    );

    // ─── Live match tools ──────────────────────────────────────────────────────

    // match_start
    custom_tool!(
        "match_start",
        MATCH_START_DESCRIPTION,
        match_start_schema(),
        ctx,
        args,
        {
            let fixture_index = match match_start_fixture_index(args) {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let mode = match require_string_param(args, "mode") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let allows_extra_time = parameter!(optional_bool_param(args, "allows_extra_time"));
            let competition_id = parameter!(optional_text_param(args, "competition_id"));
            let fixture_id = parameter!(optional_text_param(args, "fixture_id"));
            match tools_impl::live_match::match_start(
                ctx,
                fixture_index,
                mode,
                allows_extra_time,
                competition_id,
                fixture_id,
            ) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // match_step
    custom_tool!("match_step", "Advance live match by up to N minutes. Stops early at half time, before a penalty shootout, at full time, and at the minute your own side has a player sent off or seriously injured, so fewer minutes may pass than requested; the response says how many did, whom you lost and what you can do. Refused while nobody is in your goal.",
        build_schema(&[("minutes", "integer", "Number of minutes to advance")], &["minutes"]),
        ctx, args, {
            let minutes = parameter!(match_minutes(args));
            match tools_impl::live_match::match_step(ctx, minutes) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        });

    // match_command
    custom_tool!(
        "match_command",
        "Apply a tactical command during a live match (substitution, formation change, etc.). \
         If your side loses its goalkeeper, match_step is refused until somebody is in goal: \
         substitute a reserve goalkeeper on, or put an outfield player there with PutInGoal",
        build_schema(
            &[(
                "command_json",
                "string",
                "Match command as JSON (see engine MatchCommand type)"
            )],
            &["command_json"]
        ),
        ctx,
        args,
        {
            let command_json = match require_string_param(args, "command_json") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::live_match::match_command(ctx, command_json) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // match_snapshot
    real_tool!(
        "match_snapshot",
        "Get current live match state without advancing time: score, phase, possession, and who is \
         off the pitch and why",
        tools_impl::live_match::match_snapshot
    );

    // match_set_shootout_order
    custom_tool!(
        "match_set_shootout_order",
        "Set the order your side takes its penalty shootout kicks in. Allowed once the shootout \
         has started and before its first kick; match_snapshot lists your eligible players in \
         their current order",
        build_schema(
            &[(
                "player_ids",
                "array",
                "Every player in your shootout order, reordered: the same players, none missing or added"
            )],
            &["player_ids"]
        ),
        ctx,
        args,
        {
            let player_ids = match require_string_array_param(args, "player_ids") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::live_match::match_set_shootout_order(ctx, player_ids) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // match_finish
    real_tool!(
        "match_finish",
        "Finish the live match, apply results, and clean up",
        tools_impl::live_match::match_finish
    );

    // match_team_talk
    custom_tool!(
        "match_team_talk",
        "Give a team talk: at half-time (or half-time of extra time) of a live match, or once after your match has finished (after match_finish). One per moment; refused at any other time. The game reads the score for your side; you choose the tone",
        build_schema(
            &[(
                "tone",
                "string",
                "Talk tone: calm, motivational, assertive, aggressive, praise, disappointed"
            ),],
            &["tone"]
        ),
        ctx,
        args,
        {
            let tone = match require_string_param(args, "tone") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::live_match::match_team_talk(ctx, tone) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    // match_press_conference — derives team/score from game state to prevent fabrication
    custom_tool!("match_press_conference", "Submit press conference answers after a match, once per match (team and score derived from game state)",
        press_conference_schema(),
        ctx, args, {
            let answers_json = match require_string_param(args, "answers_json") { Ok(v) => v, Err(e) => return Ok(e) };
            match tools_impl::live_match::match_press_conference(ctx, answers_json) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        });

    router
}

// ─── Additional schema helpers for id_tool! ─────────────────────────────────

fn staff_id_schema() -> Arc<serde_json::Map<String, serde_json::Value>> {
    param_schema("staff_id", "Staff member entity ID")
}

fn team_id_schema() -> Arc<serde_json::Map<String, serde_json::Value>> {
    param_schema("team_id", "Team entity ID")
}

fn save_id_schema() -> Arc<serde_json::Map<String, serde_json::Value>> {
    param_schema("save_id", "Save ID to load")
}

fn assignment_id_schema() -> Arc<serde_json::Map<String, serde_json::Value>> {
    param_schema("assignment_id", "Scouting assignment ID")
}

// ─── Tool catalog for help tools ─────────────────────────────────────────────
// Single source of truth for tool names, descriptions, and categories.
//
// ⚠️  WHEN ADDING A NEW MCP TOOL:
//     1. Add the route registration in build_tool_router() above
//     2. Add the (name, description, category) entry here in tool_catalog()
//     3. Add the implementation in the appropriate tools_impl/ sub-module
//     4. If the tool mutates state, emit "game-state-changed" via ctx.app_handle
//     5. If it should be disabled in competition mode, add it to config.rs disabled_tools()
//     6. Update the tool tables in docs/MCP_SERVER.md
//     7. Add its CATALOG entry and typed method in crates/mcp-e2e/src/tools.rs
//
// The catalog and the router MUST stay in sync — help_find_tool searches only
// the catalog, so a missing entry means the tool is invisible to agents.

/// Returns the full catalog of MCP tools as (name, description, category) tuples.
pub fn tool_catalog() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        // Ping
        ("ping", "Check if the MCP server is alive", "Utility"),
        // Information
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
        // Time
        (
            "time_advance",
            "Advance one day; refuses on a standing warning unless continue_anyway is true",
            "Time",
        ),
        (
            "time_skip_to_match_day",
            "Fast-forward to next match day",
            "Time",
        ),
        (
            "time_check_blockers",
            "Check if anything blocks time advancement",
            "Time",
        ),
        // Squad
        (
            "squad_get",
            "Squad overview with starting XI and bench",
            "Squad",
        ),
        ("squad_set_formation", "Change formation", "Squad"),
        ("squad_set_starting_xi", "Set starting eleven", "Squad"),
        ("squad_set_play_style", "Change play style", "Squad"),
        (
            "squad_set_match_roles",
            "Set captain and set-piece takers",
            "Squad",
        ),
        (
            "squad_auto_set_pieces",
            "Auto-assign set-piece takers based on attributes",
            "Squad",
        ),
        (
            "squad_set_player_role",
            "Set player squad role (starter/substitute/reserve)",
            "Squad",
        ),
        // Training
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
        // Transfers
        (
            "transfer_market_browse",
            "Browse transfer market",
            "Transfers",
        ),
        ("transfer_make_bid", "Make a transfer bid", "Transfers"),
        (
            "transfer_preview_bid",
            "Preview financial impact of a transfer bid",
            "Transfers",
        ),
        (
            "transfer_respond_to_offer",
            "Accept or reject a transfer offer",
            "Transfers",
        ),
        (
            "transfer_counter_offer",
            "Counter a transfer offer",
            "Transfers",
        ),
        (
            "transfer_toggle_listed",
            "Toggle transfer-listed status",
            "Transfers",
        ),
        (
            "transfer_toggle_loan",
            "Toggle loan-listed status",
            "Transfers",
        ),
        (
            "transfer_free_agent_offer",
            "Sign a free agent",
            "Transfers",
        ),
        (
            "transfer_free_agent_preview",
            "Preview financial impact of signing a free agent",
            "Transfers",
        ),
        // Contracts
        (
            "contract_propose_renewal",
            "Propose contract renewal",
            "Contracts",
        ),
        (
            "contract_delegate_renewals",
            "Delegate contract renewals to staff",
            "Contracts",
        ),
        (
            "contract_set_exit_intent",
            "Set exit intent on a player contract",
            "Contracts",
        ),
        (
            "contract_clear_exit_intent",
            "Clear exit intent on a player contract",
            "Contracts",
        ),
        (
            "contract_terminate",
            "Terminate a player contract",
            "Contracts",
        ),
        (
            "contract_preview_renewal",
            "Preview financial impact of contract renewal",
            "Contracts",
        ),
        (
            "contract_preview_termination",
            "Preview cost of terminating contract",
            "Contracts",
        ),
        // Inbox
        (
            "inbox_get_messages",
            "Get inbox messages with their text and the action and option ids to resolve them",
            "Inbox",
        ),
        (
            "inbox_get_archived",
            "Get archived (older, read) inbox messages",
            "Inbox",
        ),
        ("inbox_mark_read", "Mark message as read", "Inbox"),
        ("inbox_mark_all_read", "Mark all messages as read", "Inbox"),
        ("inbox_delete", "Delete a message", "Inbox"),
        ("inbox_clear_old", "Clear old messages", "Inbox"),
        (
            "inbox_resolve_action",
            INBOX_RESOLVE_ACTION_DESCRIPTION,
            "Inbox",
        ),
        // Club
        ("club_upgrade_facility", "Upgrade a club facility", "Club"),
        (
            "club_reallocate_board_envelopes",
            "Reallocate weekly wage permission against the transfer limit without moving cash",
            "Club",
        ),
        (
            "club_request_board_support",
            "Request board support for transfer budget or wage bill",
            "Club",
        ),
        (
            "club_request_marketing",
            "Request marketing campaign",
            "Club",
        ),
        (
            "club_request_sponsor_pitch",
            "Request sponsor pitch",
            "Club",
        ),
        ("staff_hire", "Hire staff member", "Club"),
        ("staff_release", "Release staff member", "Club"),
        (
            "staff_get",
            "List all staff (your team + available)",
            "Club",
        ),
        // Scouting
        (
            "scout_youth_start",
            "Start youth scouting assignment",
            "Scouting",
        ),
        (
            "scout_youth_cancel",
            "Cancel youth scouting assignment",
            "Scouting",
        ),
        (
            "scout_youth_reassign",
            "Reassign youth scouting parameters",
            "Scouting",
        ),
        (
            "scout_get_reports",
            "Get completed scout reports",
            "Scouting",
        ),
        ("scout_send", "Send scout to report on a player", "Scouting"),
        // Season
        (
            "season_check_complete",
            "Check if season is complete and ready to advance",
            "Season",
        ),
        (
            "season_advance",
            "Roll over a completed season (may be fired); use time_advance for one day",
            "Season",
        ),
        ("season_get_awards", "Get end-of-season awards", "Season"),
        (
            "season_get_league_awards",
            "Get the award winners recorded for one league's finished season",
            "Season",
        ),
        (
            "season_board_expectation",
            "The board's target for your league season (place or points), your progress, whether \
             you are on course, and what the board blames for any fall; check it before the board \
             warns you",
            "Season",
        ),
        // Game Lifecycle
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
        ("game_list_saves", GAME_LIST_SAVES_DESCRIPTION, "Game Lifecycle"),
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
        (
            "game_is_finished",
            "Check if game is finished",
            "Game Lifecycle",
        ),
        // Live Match
        ("match_start", MATCH_START_DESCRIPTION, "Live Match"),
        (
            "match_step",
            "Advance the live match by up to N minutes; stops when your side loses a player",
            "Live Match",
        ),
        (
            "match_command",
            "Apply a tactical command during a live match",
            "Live Match",
        ),
        (
            "match_snapshot",
            "Get current match state, and who is off the pitch, without advancing time",
            "Live Match",
        ),
        (
            "match_set_shootout_order",
            "Set your side's penalty shootout order before the first kick",
            "Live Match",
        ),
        (
            "match_finish",
            "Finish the match, apply results",
            "Live Match",
        ),
        (
            "match_team_talk",
            "Give the half-time or post-match team talk (once per moment, context from the score)",
            "Live Match",
        ),
        (
            "match_press_conference",
            "Submit press conference answers after a match",
            "Live Match",
        ),
        // Jobs
        ("jobs_available", "List current job openings", "Jobs"),
        ("jobs_apply", JOBS_APPLY_DESCRIPTION, "Jobs"),
        // Help
        ("help_find_tool", "Search tools by keyword", "Help"),
        (
            "help_list_categories",
            "List all tool categories with tool counts",
            "Help",
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(json: serde_json::Value) -> Option<serde_json::Map<String, serde_json::Value>> {
        json.as_object().cloned()
    }

    fn failure_text(result: CallToolResult) -> String {
        result.content[0].as_text().expect("text").text.clone()
    }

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

    /// Given either tool in the catalog, when I look up the IDs, then the entry
    /// tells me how to go from the fixture list to today's match.
    #[test]
    fn the_catalog_links_the_fixture_list_to_match_start() {
        for (tool, other) in [
            ("info_fixtures", "match_start"),
            ("match_start", "info_fixtures"),
        ] {
            let (_, description, _) = tool_catalog()
                .into_iter()
                .find(|(name, _, _)| *name == tool)
                .expect("catalog entry");
            for term in [other, "competition_id", "fixture_id", "today"] {
                assert!(
                    description.contains(term),
                    "{tool} lacks {term}: {description}"
                );
            }
        }
    }

    /// Given the match_start schema, when I read either ID, then it points to info_fixtures.
    #[test]
    fn both_match_start_ids_point_to_the_fixture_list() {
        let schema = match_start_schema();
        for id in ["competition_id", "fixture_id"] {
            let description = schema["properties"][id]["description"].as_str().unwrap();
            assert!(description.contains("info_fixtures"), "{description}");
        }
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

    /// Given each required-parameter helper
    /// When the value is absent, null, of the wrong type or out of range
    /// Then absent and null are `missingParameter`, anything else present is `invalidParameter`.
    #[test]
    fn a_present_value_of_the_wrong_type_is_invalid_not_missing() {
        fn key_of(result: CallToolResult) -> String {
            result.structured_content.unwrap()["error"]["key"]
                .as_str()
                .unwrap()
                .to_string()
        }
        let absent = args(serde_json::json!({}));
        let null = args(serde_json::json!({"p": null}));
        let wrong = args(serde_json::json!({"p": {"nested": 1}}));
        let negative = args(serde_json::json!({"p": -1}));
        let huge = args(serde_json::json!({"p": 4_294_967_296_u64}));

        for a in [&absent, &null] {
            assert_eq!(
                key_of(require_string_param(a, "p").unwrap_err()),
                "be.error.mcp.missingParameter"
            );
            assert_eq!(
                key_of(require_u64_param(a, "p").unwrap_err()),
                "be.error.mcp.missingParameter"
            );
            assert_eq!(
                key_of(require_u32_param(a, "p").unwrap_err()),
                "be.error.mcp.missingParameter"
            );
            assert_eq!(
                key_of(require_i64_param(a, "p").unwrap_err()),
                "be.error.mcp.missingParameter"
            );
            assert_eq!(
                key_of(require_bool_param(a, "p").unwrap_err()),
                "be.error.mcp.missingParameter"
            );
        }
        assert_eq!(
            key_of(require_string_param(&wrong, "p").unwrap_err()),
            "be.error.mcp.invalidParameter"
        );
        assert_eq!(
            key_of(require_u64_param(&wrong, "p").unwrap_err()),
            "be.error.mcp.invalidParameter"
        );
        assert_eq!(
            key_of(require_u64_param(&negative, "p").unwrap_err()),
            "be.error.mcp.invalidParameter"
        );
        assert_eq!(
            key_of(require_u32_param(&huge, "p").unwrap_err()),
            "be.error.mcp.invalidParameter"
        );
        assert_eq!(
            key_of(require_i64_param(&wrong, "p").unwrap_err()),
            "be.error.mcp.invalidParameter"
        );
        assert_eq!(require_i64_param(&negative, "p").ok(), Some(-1));
        assert_eq!(
            key_of(require_bool_param(&wrong, "p").unwrap_err()),
            "be.error.mcp.invalidParameter"
        );
        let empty = args(serde_json::json!({"p": ""}));
        assert_eq!(
            key_of(require_string_param(&empty, "p").unwrap_err()),
            "be.error.mcp.missingParameter"
        );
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
        let input = args(serde_json::json!({"player_id":"team1-player-0", "focus":0}));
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

    /// Given optional match duties, when any player id is not text, then the assignment cannot be cleared.
    #[test]
    fn a_malformed_match_duty_is_refused() {
        for field in [
            "captain",
            "vice_captain",
            "penalty_taker",
            "free_kick_taker",
            "corner_taker",
        ] {
            let input = args(serde_json::json!({(field): false}));
            let error = match_role_params(&input).unwrap_err();
            assert_eq!(
                failure_text(error),
                format!("Parameter {field} must be a string")
            );
        }
    }

    /// Given a youth search, when an option is not text, then no default is substituted.
    #[test]
    fn a_malformed_search_choice_is_refused() {
        for field in ["region", "objective", "target_position"] {
            let input = args(serde_json::json!({(field): 42}));
            let error = youth_search_params(&input).unwrap_err();
            assert_eq!(
                failure_text(error),
                format!("Parameter {field} must be a string")
            );
        }
    }

    /// Given a renewal list, when a player id is malformed, then the delegation cannot change scope.
    #[test]
    fn renewal_delegation_refuses_a_malformed_list() {
        for ids in [serde_json::json!("one"), serde_json::json!(["one", 2])] {
            let input = args(serde_json::json!({"player_ids": ids}));
            let error = optional_player_ids(&input).unwrap_err();
            assert_eq!(
                failure_text(error),
                "Parameter player_ids must be an array of strings"
            );
        }
    }

    /// Given no renewal list, when delegation is requested, then it still covers all expiring contracts.
    #[test]
    fn an_omitted_renewal_list_keeps_its_default() {
        assert_eq!(optional_player_ids(&None).unwrap(), None);
        assert_eq!(
            optional_player_ids(&args(serde_json::json!({"player_ids":null}))).unwrap(),
            None
        );
    }

    /// Given an explicit renewal list, when it is valid, then it stays distinct from omission.
    #[test]
    fn an_explicit_renewal_list_keeps_its_scope() {
        let input = args(serde_json::json!({"player_ids":["b", "a"]}));
        assert_eq!(
            optional_player_ids(&input).unwrap(),
            Some(vec!["b".to_string(), "a".to_string()])
        );
    }

    /// Given a match index, when an identity field has the wrong type, then the index cannot mask it.
    #[test]
    fn a_malformed_fixture_identity_cannot_fall_back_to_an_index() {
        for field in ["competition_id", "fixture_id"] {
            let input = args(serde_json::json!({"fixture_index": 0, (field): 1}));
            assert!(match_start_fixture_index(&input).is_err());
        }
    }

    /// Given an oversized step, when its minutes are read, then the count cannot wrap to one minute.
    #[test]
    fn match_minutes_cannot_wrap_around() {
        let input = args(serde_json::json!({"minutes": 65537}));
        assert!(match_minutes(&input).is_err());
    }

    /// Given a required array of strings that is absent, null, not an array, or has an entry
    /// that is not a string,
    /// When it is read,
    /// Then absent and null are `missingParameter`, the others `invalidParameter`, and a
    /// well-formed array is returned whole and in order.
    #[test]
    fn a_string_array_parameter_drops_nothing_quietly() {
        fn key_of(result: CallToolResult) -> String {
            result.structured_content.unwrap()["error"]["key"]
                .as_str()
                .unwrap()
                .to_string()
        }
        for absent in [serde_json::json!({}), serde_json::json!({"p": null})] {
            assert_eq!(
                key_of(require_string_array_param(&args(absent), "p").unwrap_err()),
                "be.error.mcp.missingParameter"
            );
        }
        for wrong in [
            serde_json::json!({"p": "a"}),
            serde_json::json!({"p": ["a", 1]}),
        ] {
            assert_eq!(
                key_of(require_string_array_param(&args(wrong), "p").unwrap_err()),
                "be.error.mcp.invalidParameter"
            );
        }
        assert_eq!(
            require_string_array_param(&args(serde_json::json!({"p": ["b", "a"]})), "p").ok(),
            Some(vec!["b".to_string(), "a".to_string()])
        );
    }

    /// Given an optional flag that is absent or null
    /// When it is read
    /// Then it is off.
    #[test]
    fn an_optional_flag_left_out_is_off() {
        for left_out in [serde_json::json!({}), serde_json::json!({"p": null})] {
            assert_eq!(
                optional_flag_param(&args(left_out.clone()), "p").ok(),
                Some(false),
                "{left_out}"
            );
        }
    }

    /// Given an optional flag that is true or false
    /// When it is read
    /// Then it is what the agent sent.
    #[test]
    fn an_optional_flag_that_is_sent_is_itself() {
        for sent in [true, false] {
            assert_eq!(
                optional_flag_param(&args(serde_json::json!({"p": sent})), "p").ok(),
                Some(sent)
            );
        }
    }

    /// Given an optional flag sent as the text "true"
    /// When it is read
    /// Then it is refused by name: the agent is told, not refused again over the same warnings.
    #[test]
    fn an_optional_flag_that_is_not_a_boolean_is_refused() {
        let refused = optional_flag_param(&args(serde_json::json!({"p": "true"})), "p");

        assert_eq!(
            failure_text(refused.unwrap_err()),
            "Parameter p must be a boolean"
        );
    }

    /// Given an agent reading what `time_advance` offers
    /// When it reads the schema and the catalog entry
    /// Then both name `continue_anyway`, and the schema does not require it.
    #[test]
    fn time_advance_tells_agents_they_may_continue_anyway() {
        let schema = time_advance_schema();
        let (_, description, _) = tool_catalog()
            .into_iter()
            .find(|(name, _, _)| *name == "time_advance")
            .expect("the catalog lists time_advance");

        assert_eq!(schema["properties"][CONTINUE_ANYWAY]["type"], "boolean");
        assert_eq!(schema.get("required"), None);
        assert!(description.contains(CONTINUE_ANYWAY), "{description}");
    }

    /// Given a seed above i64::MAX, a negative seed and a fractional one
    /// When each is read
    /// Then the large one is accepted and the others are refused by name.
    #[test]
    fn a_seed_may_use_the_whole_u64_range() {
        assert_eq!(
            optional_u64_param(&args(serde_json::json!({"seed": u64::MAX})), "seed").ok(),
            Some(Some(u64::MAX))
        );
        let negative = optional_u64_param(&args(serde_json::json!({"seed": -1})), "seed");
        assert_eq!(
            failure_text(negative.unwrap_err()),
            "Parameter seed must not be negative"
        );
        let fractional = optional_u64_param(&args(serde_json::json!({"seed": 1.5})), "seed");
        assert_eq!(
            failure_text(fractional.unwrap_err()),
            "Parameter seed must be an integer"
        );
    }

    /// Given a start_phase that is present but not a string
    /// When it is read
    /// Then it is refused instead of silently defaulting.
    #[test]
    fn a_non_string_start_phase_is_refused() {
        let refused =
            optional_text_param(&args(serde_json::json!({"start_phase": 3})), "start_phase");
        assert_eq!(
            failure_text(refused.unwrap_err()),
            "Parameter start_phase must be a string"
        );
        assert_eq!(
            optional_text_param(&args(serde_json::json!({})), "start_phase").ok(),
            Some(None)
        );
    }

    fn history_depth(given: serde_json::Value) -> Result<Option<u32>, CallToolResult> {
        optional_u32_param(&args(given), "history_depth_years")
    }

    /// Given a history_depth_years of 0 and one that is absent
    /// When each is read
    /// Then 0 is kept apart from absent, which means the default.
    #[test]
    fn a_history_depth_of_zero_is_not_an_absent_one() {
        let zero = history_depth(serde_json::json!({"history_depth_years": 0}));
        let absent = history_depth(serde_json::json!({}));

        assert_eq!(zero.ok(), Some(Some(0)));
        assert_eq!(absent.ok(), Some(None));
    }

    /// Given a negative history_depth_years
    /// When it is read
    /// Then it is refused.
    #[test]
    fn a_negative_history_depth_is_refused() {
        let negative = history_depth(serde_json::json!({"history_depth_years": -1}));
        assert_eq!(
            failure_text(negative.unwrap_err()),
            "Parameter history_depth_years must be a non-negative integer below 2^32"
        );
    }

    use std::collections::{BTreeMap, BTreeSet};

    /// Given the competition-mode decision (the raw dump is not available to a competition agent)
    /// When the docs and the registration are read
    /// Then both say so, and every tool the mode hides is named in the docs.
    #[test]
    fn the_docs_match_the_competition_mode_decision() {
        let docs = include_str!("../../../docs/MCP_SERVER.md");
        let competition_docs = docs
            .split("## Competition Mode\n")
            .nth(1)
            .expect("competition-mode documentation")
            .split("\n---")
            .next()
            .unwrap();
        for tool in crate::mcp_server::config::McpMode::Competition.disabled_tools() {
            assert!(
                competition_docs.contains(&format!("- `{tool}`")),
                "the competition-mode docs list no bullet for the hidden tool {tool}"
            );
        }
        let info_source = include_str!("tools_impl/info.rs");
        let info_comment = info_source.split("pub fn info_game_state").next().unwrap();
        assert!(
            info_comment.contains("not available in competition mode"),
            "the implementation comment must state the decision"
        );
        let registration = source()
            .split("// info_game_state")
            .nth(1)
            .unwrap()
            .split("tools_impl::info::info_game_state")
            .next()
            .unwrap();
        assert!(registration.contains("hidden in competition mode"));
        let description = registration
            .lines()
            .filter_map(first_string_literal)
            .nth(1)
            .expect("registered tool description");
        assert!(description.contains("not available in competition mode"));
    }

    /// The tool reference of `docs/MCP_SERVER.md`.
    fn tool_reference() -> &'static str {
        include_str!("../../../docs/MCP_SERVER.md")
            .split_once("\n## Tool Reference\n")
            .expect("the docs have a tool reference")
            .1
            .split("\n## ")
            .next()
            .unwrap()
    }

    /// A category heading's name and tool count: `### Club (8 tools)` gives `("Club", 8)`. A heading
    /// without a count is not a category.
    fn category_heading(line: &str) -> Option<(&str, usize)> {
        let (name, count) = line.strip_prefix("### ")?.rsplit_once(" (")?;
        let count = count
            .strip_suffix(" tools)")
            .or_else(|| count.strip_suffix(" tool)"))?;
        Some((name, count.parse().ok()?))
    }

    /// The (category, tool) pair of every row in the category tables of `reference`.
    fn documented_tools(reference: &str) -> Vec<(&str, &str)> {
        let mut category = None;
        let mut tools = Vec::new();
        for line in reference.lines() {
            if line.starts_with("### ") {
                category = category_heading(line).map(|(name, _)| name);
            }
            let row = line
                .strip_prefix("| `")
                .and_then(|first_cell| first_cell.split_once("` |"));
            if let (Some(category), Some((tool, _))) = (category, row) {
                tools.push((category, tool));
            }
        }
        tools
    }

    /// Given an agent looking up game_list_saves
    /// When the catalog and the docs describe it
    /// Then both say the same, the in-game progress included.
    #[test]
    fn the_save_list_is_described_alike_in_the_catalog_and_the_docs() {
        let (_, description, _) = tool_catalog()
            .into_iter()
            .find(|(name, _, _)| *name == "game_list_saves")
            .expect("the save list in the catalog");

        assert!(description.contains("in-game progress"));
        assert!(tool_reference().contains(&format!("| `game_list_saves` | {description} |")));
    }

    /// Given the tool catalog
    /// When the first line of the docs' tool reference is read
    /// Then it states how many tools and how many categories the catalog has.
    #[test]
    fn the_docs_state_how_many_tools_and_categories_there_are() {
        let catalog = tool_catalog();
        let categories: BTreeSet<_> = catalog.iter().map(|(_, _, category)| category).collect();
        let stated = format!(
            "{} tools are available across {} categories.",
            catalog.len(),
            categories.len()
        );

        // At the start of a line: "197 tools" also contains "97 tools".
        assert!(
            tool_reference()
                .lines()
                .any(|line| line.starts_with(&stated)),
            "docs/MCP_SERVER.md does not say: {stated}"
        );
    }

    /// Given the tool catalog
    /// When the category headings in the docs are read
    /// Then there is one for each category, with the number of tools the catalog has in it.
    #[test]
    fn each_category_heading_in_the_docs_counts_its_tools() {
        let mut in_catalog = BTreeMap::new();
        for (_, _, category) in tool_catalog() {
            *in_catalog.entry(category).or_insert(0_usize) += 1;
        }
        let mut in_docs: Vec<_> = tool_reference()
            .lines()
            .filter_map(category_heading)
            .collect();
        in_docs.sort_unstable();

        assert_eq!(in_docs, in_catalog.into_iter().collect::<Vec<_>>());
    }

    /// Given the tool catalog
    /// When the rows of the category tables in the docs are read
    /// Then every tool has exactly one, under its own category, and no row names another tool.
    #[test]
    fn the_docs_list_every_tool_once_under_its_category() {
        let mut in_catalog: Vec<_> = tool_catalog()
            .into_iter()
            .map(|(tool, _, category)| (category, tool))
            .collect();
        in_catalog.sort_unstable();
        let mut in_docs = documented_tools(tool_reference());
        in_docs.sort_unstable();

        assert_eq!(in_docs, in_catalog);
    }

    /// Given exact fixture identity without an index, when parsed for match_start,
    /// then it reaches the shared application path with the unused index defaulted.
    #[test]
    fn exact_fixture_ids_need_no_index() {
        let args = Some(
            serde_json::json!({"competition_id":"cup", "fixture_id":"final"})
                .as_object()
                .unwrap()
                .clone(),
        );
        assert_eq!(
            match_start_fixture_index(&args).expect("exact identity needs no placeholder"),
            0
        );
    }

    /// Given index-based selection, when no index or an invalid index is supplied,
    /// then it is refused; a valid index is preserved.
    #[test]
    fn index_selection_requires_a_valid_index() {
        assert_eq!(
            match_start_fixture_index(&Some(
                serde_json::json!({"fixture_index":3})
                    .as_object()
                    .unwrap()
                    .clone()
            ))
            .unwrap(),
            3
        );
        assert!(match_start_fixture_index(&None).is_err());
        for index in [
            serde_json::json!(-1),
            serde_json::json!(4294967296_u64),
            serde_json::json!("0"),
        ] {
            let args = Some(
                serde_json::json!({"fixture_index":index})
                    .as_object()
                    .unwrap()
                    .clone(),
            );
            assert!(match_start_fixture_index(&args).is_err());
        }
    }

    /// Given exact identity and an explicitly invalid index, when parsed,
    /// then the bad input is refused rather than silently replaced.
    #[test]
    fn an_invalid_supplied_index_is_not_replaced() {
        let args = Some(
            serde_json::json!({"competition_id":"cup", "fixture_id":"final", "fixture_index":-1})
                .as_object()
                .unwrap()
                .clone(),
        );
        assert!(match_start_fixture_index(&args).is_err());
    }

    /// Given the supported press answers, when an agent reads the parameter or a refusal,
    /// then both name exactly the IDs the conference accepts.
    #[test]
    fn the_press_answer_instructions_list_every_accepted_response_id() {
        use ofm_core::news::press_conference::PressReaction;

        let schema = press_conference_schema();
        let description = schema["properties"]["answers_json"]["description"]
            .as_str()
            .unwrap();
        let refusal =
            crate::mcp_server::formatting::translate_error("be.error.liveMatch.unknownPressAnswer");
        let mut expected = [
            "humble",
            "fair",
            "positive",
            "focused",
            "grateful",
            "patience",
            "appreciate",
            "understand",
            "confident",
            "ambitious",
            "shared",
            "defiant",
            "frustrated",
            "curt",
            "evasive",
            "accept",
            "detailed",
            "apologize",
            "deflect",
            "praise",
            "demanding",
            "brief",
        ];
        expected.sort_unstable();
        for text in [description, refusal.as_str()] {
            let (_, choices) = text.split_once("response_id must be one of ").unwrap();
            let mut ids: Vec<_> = choices.trim_end_matches('.').split(", ").collect();
            ids.sort_unstable();
            assert_eq!(ids, expected);
            for id in ids {
                assert!(PressReaction::for_answer(id).is_ok(), "{id}");
            }
        }
    }

    /// Given the live match schema, when its required selectors are read,
    /// then mode is required and either an index or both identity fields select the fixture.
    #[test]
    fn the_match_start_schema_allows_either_selector() {
        let schema = match_start_schema();
        assert_eq!(schema.get("required"), Some(&serde_json::json!(["mode"])));
        assert_eq!(
            schema.get("anyOf"),
            Some(&serde_json::json!([
                {"required":["fixture_index"]}, {"required":["competition_id", "fixture_id"]}
            ]))
        );
    }

    /// This module's own source. The router is built from closures capturing an
    /// `Arc<McpContext>`, which owns a `tauri::AppHandle`, so building a real router in a unit
    /// test would mean standing up a mock Tauri application just to read a list of names. The
    /// registrations are plain, regular source text, so they are read from there instead.
    ///
    /// The hazard with any textual check is that it quietly stops matching and passes on an empty
    /// parse. `router_registrations_are_all_recognised` exists to make that impossible.
    ///
    /// This parser goes away when the router can report its registered names without a constructed
    /// `McpContext` — that is, without a `tauri::AppHandle`.
    const FULL_SOURCE: &str = include_str!("tools.rs");

    /// Everything above this test module.
    ///
    /// Necessary because the tests below quote the very patterns they count: the first draft
    /// counted ten route registrations where the router has six, having matched its own comments.
    /// Anything after the module marker is this test's text, not a registration.
    fn source() -> &'static str {
        // Split on the *last* such marker, and name `mod tests {` in it: a `#[cfg(test)]` helper
        // added higher up the file would otherwise cut production code short, and every check
        // below would start reporting on registrations it never read.
        FULL_SOURCE
            .rsplit_once("\n#[cfg(test)]\nmod tests {")
            .map(|(production_code, _)| production_code)
            .expect("this test module is introduced by `#[cfg(test)] mod tests {`")
    }

    /// Given the router source
    /// When every `Err(..) =>` arm in it is read
    /// Then each one builds its result through `err_result` or `Failure`, never by hand, so a
    /// refusal always carries its key.
    #[test]
    fn every_error_arm_routes_through_the_one_builder() {
        let offenders: Vec<&str> = source()
            .lines()
            .map(str::trim)
            .filter(|line| line.starts_with("Err(") && line.contains("=>"))
            .filter(|line| {
                let result = line
                    .split_once("=>")
                    .map_or("", |(_, result)| result.trim());
                !(result.starts_with("Ok(err_result(")
                    || result.starts_with("return Ok(e)")
                    || result.contains("Failure::"))
            })
            .collect();

        assert!(
            offenders.is_empty(),
            "error arms that do not go through `err_result` or `Failure`:\n{}",
            offenders.join("\n")
        );
    }

    /// Given every production source file of the MCP server
    /// When they are searched for the ways to build an error result
    /// Then those appear only in `result.rs` and in `text_result`, so no tool can return an
    /// error result without a structured key.
    #[test]
    fn only_the_result_builder_makes_error_results() {
        const FORBIDDEN: &[&str] = &[
            "is_error",
            "structured_error",
            "CallToolResult::success",
            "CallToolResult::error",
        ];
        let mut offenders = Vec::new();
        for (path, text) in server_sources() {
            for token in FORBIDDEN {
                if text.contains(token) {
                    offenders.push(format!("{path}: {token}"));
                }
            }
        }

        assert!(
            offenders.is_empty(),
            "built outside result.rs and text_result:\n{}",
            offenders.join("\n")
        );
    }

    /// Production code of every MCP server source except `result.rs`, with `text_result` cut out.
    fn server_sources() -> Vec<(String, String)> {
        fn collect(dir: &std::path::Path, found: &mut Vec<(String, String)>) {
            for entry in std::fs::read_dir(dir).expect("readable directory") {
                let path = entry.expect("readable entry").path();
                if path.is_dir() {
                    collect(&path, found);
                } else if path.extension().and_then(|e| e.to_str()) == Some("rs")
                    && path.file_name().and_then(|n| n.to_str()) != Some("result.rs")
                {
                    let text = std::fs::read_to_string(&path).expect("readable source");
                    found.push((path.display().to_string(), text));
                }
            }
        }

        let mut found = Vec::new();
        collect(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/mcp_server"),
            &mut found,
        );
        found
            .into_iter()
            .map(|(path, text)| {
                let production = text
                    .split("\n#[cfg(test)]")
                    .next()
                    .unwrap_or_default()
                    .to_string();
                (path, without_text_result(production))
            })
            .collect()
    }

    fn without_text_result(source: String) -> String {
        match source.find("fn text_result(") {
            Some(start) => {
                let end = source[start..]
                    .find("\n}\n")
                    .map_or(source.len(), |e| start + e + 3);
                format!("{}{}", &source[..start], &source[end..])
            }
            None => source,
        }
    }

    /// The macros every bulk registration goes through.
    const REGISTRATION_MACROS: &[&str] = &["real_tool!(", "id_tool!(", "custom_tool!("];

    /// Route registrations that live inside a `macro_rules!` definition rather than being a
    /// registration in their own right — one per macro above.
    const REGISTRATIONS_INSIDE_MACRO_DEFINITIONS: usize = REGISTRATION_MACROS.len();

    fn first_string_literal(line: &str) -> Option<&str> {
        let after_quote = line.find('"')? + 1;
        let rest = &line[after_quote..];
        let closing = rest.find('"')?;
        Some(&rest[..closing])
    }

    fn is_macro_invocation(line: &str) -> bool {
        REGISTRATION_MACROS
            .iter()
            .any(|macro_name| line.starts_with(macro_name))
    }

    /// The first string literal at or after `start`, searching at most a few lines.
    ///
    /// The bound matters: without it a registration whose name went missing would silently adopt
    /// the next literal anywhere below it, which is how a text parser turns a real defect into a
    /// plausible wrong answer. Nothing in this file puts more than three lines between a
    /// registration and its name.
    fn literal_at_or_after(lines: &[&str], start: usize) -> Option<String> {
        const LOOKAHEAD: usize = 3;

        lines
            .iter()
            .skip(start)
            .take(LOOKAHEAD + 1)
            .find_map(|line| first_string_literal(line))
            .map(String::from)
    }

    /// Tools registered through one of the registration macros, in registration order.
    ///
    /// The name is taken from the invocation line *or the lines just below it*. Requiring it on
    /// the invocation line looks simpler and is a trap: `rustfmt` splits
    /// `real_tool!("name", "desc", path);` across four lines, and it does so for 82 of the 86
    /// invocations in this file. A same-line parser therefore loses 82 names the moment the
    /// pending repo-wide format sweep lands — every check here fails at once, for no defect.
    fn macro_registered_names_in(source: &str) -> Vec<String> {
        let lines: Vec<&str> = source.lines().map(str::trim).collect();

        lines
            .iter()
            .enumerate()
            .filter(|(_, line)| is_macro_invocation(line))
            .filter_map(|(index, _)| literal_at_or_after(&lines, index))
            .collect()
    }

    fn macro_registered_names() -> Vec<String> {
        macro_registered_names_in(source())
    }

    fn macro_invocation_line_count() -> usize {
        source()
            .lines()
            .map(str::trim)
            .filter(|line| is_macro_invocation(line))
            .count()
    }

    /// The name each hand-rolled block *guards* on, paired with the name it actually *registers*.
    ///
    /// These are two independent spellings of the same tool — `if !disabled.contains(&"ping")`
    /// and `simple_tool("ping", …)` — and only the second one reaches an agent. Reading just the
    /// guard, as this module first did, means a block whose two spellings disagree passes every
    /// check while the router serves a name the catalog has never heard of.
    ///
    /// Inside the macro definitions the same guard reads `$name`, so it does not match here.
    /// The literal opening a hand-rolled registration's disable guard.
    const GUARD: &str = "if !disabled.contains(&\"";

    /// The name a hand-rolled block registers, read from the `Tool` beneath its guard at `start`.
    ///
    /// Bounded to the guard's own block — guard, an optional `let ctx = …`,
    /// `router.add_route(ToolRoute::new_dyn(`, then the name. Searching further would let a guard
    /// that wraps no registration pair up with the *next* block's tool, reporting a mismatch
    /// against a block that is perfectly correct while the recognition count stays balanced.
    fn registered_name_below(lines: &[&str], start: usize) -> Option<String> {
        const BLOCK: usize = 4;
        const REGISTRARS: &[&str] = &["simple_tool(", "Tool::new("];

        lines
            .iter()
            .enumerate()
            .skip(start)
            .take(BLOCK + 1)
            .find(|(_, below)| REGISTRARS.iter().any(|start| below.starts_with(start)))
            .and_then(|(at, _)| literal_at_or_after(lines, at))
    }

    fn hand_rolled_guard_and_registered_names_in(source: &str) -> Vec<(String, Option<String>)> {
        let lines: Vec<&str> = source.lines().map(str::trim).collect();

        lines
            .iter()
            .enumerate()
            .filter(|(_, line)| line.starts_with(GUARD))
            .filter_map(|(index, line)| {
                let guard = String::from(first_string_literal(line)?);
                Some((guard, registered_name_below(&lines, index)))
            })
            .collect()
    }

    /// Every routed name, in the order `build_tool_router` registers them, including repeats.
    ///
    /// One pass over the source rather than "all macro registrations, then all hand-rolled ones":
    /// the router interleaves the two forms, so concatenating them produces a plausible list in
    /// the wrong order. Nothing asserts on position today — `no_tool_is_routed_twice` reports
    /// which names repeat, not which registration won — but a list that claims an order it does
    /// not have is a trap for whatever asks next.
    fn routed_names_in_order_of(source: &str) -> Vec<String> {
        let lines: Vec<&str> = source.lines().map(str::trim).collect();

        lines
            .iter()
            .enumerate()
            .filter_map(|(index, line)| {
                if is_macro_invocation(line) {
                    literal_at_or_after(&lines, index)
                } else if line.starts_with(GUARD) {
                    registered_name_below(&lines, index)
                } else {
                    None
                }
            })
            .collect()
    }

    /// Tools registered by hand rather than through a macro, named as the router names them.
    ///
    /// A guard whose registration could not be read is dropped here rather than guessed at, which
    /// makes `router_registrations_are_all_recognised` fall out of balance and say so.
    fn hand_rolled_names() -> Vec<String> {
        hand_rolled_guard_and_registered_names_in(source())
            .into_iter()
            .filter_map(|(_, registered)| registered)
            .collect()
    }

    /// `routed_names` collapses these into a set, which is what the catalog comparisons need but
    /// is also exactly what hides a name registered twice.
    fn routed_names_in_order() -> Vec<String> {
        routed_names_in_order_of(source())
    }

    fn routed_names() -> BTreeSet<String> {
        routed_names_in_order().into_iter().collect()
    }

    fn catalogued_names() -> BTreeSet<String> {
        tool_catalog()
            .into_iter()
            .map(|(name, _, _)| String::from(name))
            .collect()
    }

    /// Guards every other test in this module against parsing nothing and passing anyway.
    ///
    /// A registration written in a style the parser does not recognise still adds a route, so
    /// pinning those two counts against each other turns an unrecognised style into a loud
    /// failure rather than a silently uncounted tool.
    #[test]
    fn router_registrations_are_all_recognised() {
        let registrations = source().matches("add_route(").count();
        let hand_rolled = hand_rolled_names().len();

        assert_eq!(
            registrations,
            REGISTRATIONS_INSIDE_MACRO_DEFINITIONS + hand_rolled,
            "found {registrations} route registrations but recognised {hand_rolled} hand-rolled \
             ones plus {REGISTRATIONS_INSIDE_MACRO_DEFINITIONS} inside macro definitions. A tool \
             was registered in a style this test cannot see — teach it the new style rather than \
             deleting the assertion, or the catalog checks below start passing for tools they \
             never examined.",
        );

        assert_eq!(
            macro_registered_names().len(),
            macro_invocation_line_count(),
            "a registration macro was invoked without a tool name in the three lines below it, so \
             its name could not be extracted",
        );
    }

    /// The other half of the recognition guard: every *textual* use of a registration macro has
    /// to be one this parser counted.
    ///
    /// `is_macro_invocation` asks whether the trimmed line *starts with* the macro name, so
    /// anything sharing that line — `#[cfg(feature = "x")] real_tool!("secret", …)` — is invisible
    /// and its tool would be routed without ever being compared against the catalog. Counting
    /// occurrences instead of trusting the line shape turns that into a failure.
    #[test]
    fn every_macro_invocation_is_recognised() {
        let occurrences: usize = REGISTRATION_MACROS
            .iter()
            .map(|macro_name| source().matches(macro_name).count())
            .sum();

        assert_eq!(
            occurrences,
            macro_invocation_line_count(),
            "found {occurrences} uses of a registration macro but only \
             {} of them begin a line. One is written in a shape this parser skips — most likely \
             an attribute or another statement sharing the line — so its tool is routed without \
             ever being checked against the catalog.",
            macro_invocation_line_count(),
        );
    }

    /// A hand-rolled tool spells its name twice: once in the disable guard and once in the `Tool`
    /// handed to `add_route`. Only the second reaches an agent, and nothing makes them agree.
    ///
    /// This is the gap that made the rest of this module honest-looking rather than honest: the
    /// checks below all read the guard, so renaming only the registered tool left every one of
    /// them green while `help_find_tool` advertised a name the router no longer served.
    #[test]
    fn hand_rolled_guards_match_the_names_they_register() {
        let pairs = hand_rolled_guard_and_registered_names_in(source());

        let unreadable: Vec<&String> = pairs
            .iter()
            .filter(|(_, registered)| registered.is_none())
            .map(|(guard, _)| guard)
            .collect();

        assert!(
            unreadable.is_empty(),
            "no `simple_tool(\"…\")` or `Tool::new(\"…\")` found beneath these disable guards: \
             {unreadable:?}. Either the guard wraps no registration, or the registration is \
             written in a shape this parser cannot read — in which case its tool is routed \
             without ever being compared against the catalog.",
        );

        let disagreements: Vec<(&String, &String)> = pairs
            .iter()
            .filter_map(|(guard, registered)| Some((guard, registered.as_ref()?)))
            .filter(|(guard, registered)| guard != registered)
            .collect();

        assert!(
            disagreements.is_empty(),
            "these hand-rolled tools guard on one name and register another (guard, registered): \
             {disagreements:?}. Agents call the registered name; the disable list and this test \
             read the guard. Make them the same literal.",
        );
    }

    /// A hand-rolled block with only one route in it, so the fixtures below stay readable.
    fn hand_rolled_block(guard: &str, registered: &str) -> String {
        format!(
            "if !disabled.contains(&\"{guard}\".to_string()) {{\n    \
             router.add_route(ToolRoute::new_dyn(\n        \
             simple_tool(\"{registered}\", \"desc\"),\n    ));\n}}\n"
        )
    }

    /// Proves the guard/registration comparison actually bites. Without it the assertion above
    /// would pass just as happily against a parser that compared a name with itself.
    #[test]
    fn a_guard_that_disagrees_with_its_registration_is_caught() {
        let agreeing = hand_rolled_block("ping", "ping");
        let disagreeing = hand_rolled_block("ping", "pong");

        assert_eq!(
            hand_rolled_guard_and_registered_names_in(&agreeing),
            vec![(String::from("ping"), Some(String::from("ping")))],
        );
        assert_eq!(
            hand_rolled_guard_and_registered_names_in(&disagreeing),
            vec![(String::from("ping"), Some(String::from("pong")))],
            "the parser must report the registered name, not the guard name twice",
        );
    }

    /// A guard that wraps no registration must come back empty-handed rather than adopting the
    /// next block's tool.
    ///
    /// Searching the whole remaining file for a `Tool` looks harmless and is not: a stray guard
    /// then pairs with a registration far below it, and the mismatch is reported against a block
    /// that is perfectly correct. It also lets the recognition count stay balanced — one
    /// unreadable registration cancelling one stray guard — which is precisely the arithmetic
    /// that check exists to prevent.
    #[test]
    fn a_guard_with_no_registration_beneath_it_pairs_with_nothing() {
        let stray = format!(
            "if !disabled.contains(&\"stray\".to_string()) {{\n    tidy_up();\n}}\n\n{}",
            hand_rolled_block("ping", "ping"),
        );

        assert_eq!(
            hand_rolled_guard_and_registered_names_in(&stray),
            vec![
                (String::from("stray"), None),
                (String::from("ping"), Some(String::from("ping"))),
            ],
        );
    }

    /// The two registration forms are interleaved in `build_tool_router`, so the ordered list has
    /// to be read in one pass rather than assembled form by form.
    #[test]
    fn routed_names_follow_the_order_the_router_registers_them() {
        let source = format!(
            "real_tool!(\"first\", \"desc\", path);\n{}real_tool!(\"third\", \"desc\", path);\n",
            hand_rolled_block("second", "second"),
        );

        assert_eq!(
            routed_names_in_order_of(&source),
            vec!["first", "second", "third"],
            "a macro registration between two hand-rolled ones must keep its place",
        );
    }

    /// Proves the name extraction survives `rustfmt`.
    ///
    /// The second fixture is the exact shape the formatter produces, and it is not hypothetical:
    /// running `rustfmt` over this file today reflows 82 of its 86 invocations into it. Before
    /// this test existed the parser read only the invocation line and would have found nothing
    /// there.
    #[test]
    fn a_registration_split_across_lines_is_still_read() {
        let same_line = "real_tool!(\"game_status\", \"desc\", tools_impl::info::game_status);\n";
        let reflowed = "real_tool!(\n    \"game_status\",\n    \"desc\",\n    \
                        tools_impl::info::game_status\n);\n";

        assert_eq!(macro_registered_names_in(same_line), vec!["game_status"]);
        assert_eq!(
            macro_registered_names_in(reflowed),
            vec!["game_status"],
            "rustfmt splits long registrations across lines; a same-line parser loses the name",
        );
    }

    /// `ToolRouter::add_route` stores routes with `HashMap::insert` (rmcp 1.7,
    /// `handler/server/router/tool.rs`), so registering a name twice does not fail — the second
    /// registration silently replaces the first handler, and the tool starts answering with
    /// another tool's implementation.
    ///
    /// Nothing else here can see that. The set comparisons below dedupe, and the recognition
    /// count rises consistently because both the invocation count and the extracted-name count go
    /// up together.
    #[test]
    fn no_tool_is_routed_twice() {
        let mut seen = BTreeSet::new();
        let duplicates: Vec<String> = routed_names_in_order()
            .into_iter()
            .filter(|name| !seen.insert(name.clone()))
            .collect();

        assert!(
            duplicates.is_empty(),
            "these tools are registered more than once: {duplicates:?}. The router keeps the last \
             registration, so the earlier handler is unreachable and the tool answers as whatever \
             was registered after it.",
        );
    }

    /// `help_find_tool` searches only the catalog, so a routed tool missing from it is callable
    /// but undiscoverable. Until now this was prevented only by a ⚠️ in a comment.
    #[test]
    fn every_routed_tool_is_in_the_catalog() {
        let catalogued = catalogued_names();
        let missing: Vec<String> = routed_names()
            .into_iter()
            .filter(|name| !catalogued.contains(name))
            .collect();

        assert!(
            missing.is_empty(),
            "registered in build_tool_router() but absent from tool_catalog():\n\n  {missing:?}\n\n\
             help_find_tool searches only the catalog, so an agent can never discover these. Add a \
             (name, description, category) entry — see the checklist above tool_catalog().",
        );
    }

    /// The reverse direction, which is worse: a catalogued tool with no route is advertised to
    /// agents and then fails when called.
    #[test]
    fn every_catalogued_tool_has_a_route() {
        let routed = routed_names();
        let missing: Vec<String> = catalogued_names()
            .into_iter()
            .filter(|name| !routed.contains(name))
            .collect();

        assert!(
            missing.is_empty(),
            "listed in tool_catalog() but never registered in build_tool_router():\n\n  \
             {missing:?}\n\n\
             Agents will find these via help_find_tool and get an unknown-tool error on call.",
        );
    }

    /// Given the end-to-end client's list of tools and its typed methods
    /// When each is compared with the tools the router registers
    /// Then the three name the same tools. Parameters and their types are compared by
    ///      `catalog_matches_the_live_server`, which needs a running server.
    #[test]
    fn the_end_to_end_client_covers_every_routed_tool() {
        let client = include_str!("../../crates/mcp-e2e/src/tools.rs");
        let names_after = |text: &str, opening: &str| -> BTreeSet<String> {
            text.split(opening)
                .skip(1)
                .filter_map(|entry| entry.split('"').nth(1))
                .map(String::from)
                .collect()
        };
        let listed = client
            .split_once("pub const CATALOG")
            .and_then(|(_, rest)| rest.split_once("\n];"))
            .map(|(entries, _)| names_after(entries, "\n    ("))
            .expect("the client's CATALOG");

        assert_eq!(
            listed,
            routed_names(),
            "CATALOG in crates/mcp-e2e/src/tools.rs"
        );
        assert_eq!(
            names_after(client, "self.call("),
            routed_names(),
            "the typed methods in crates/mcp-e2e/src/tools.rs"
        );
    }

    #[test]
    fn the_catalog_has_no_duplicate_entries() {
        let catalog = tool_catalog();
        let unique: BTreeSet<&str> = catalog.iter().map(|(name, _, _)| *name).collect();

        assert_eq!(
            catalog.len(),
            unique.len(),
            "tool_catalog() lists {} entries but only {} distinct names; a duplicate makes \
             help_find_tool report the same tool twice",
            catalog.len(),
            unique.len(),
        );
    }
}
