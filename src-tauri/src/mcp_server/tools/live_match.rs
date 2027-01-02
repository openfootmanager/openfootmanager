use super::params::{
    match_minutes, match_start_fixture_index, optional_bool_param, optional_text_param,
    require_string_array_param, require_string_param,
};
use super::schema::{build_schema, param_schema};
use super::{err_result, CatalogEntry, Registrar};
use crate::mcp_server::result::success;
use crate::mcp_server::tools_impl;
use std::sync::Arc;

fn press_conference_schema() -> Arc<serde_json::Map<String, serde_json::Value>> {
    let description = format!(
        "JSON array of answer objects, one per question, with question_id, response_id, \
         response_text, and optionally player_id. {}",
        crate::mcp_server::formatting::press_answer_choices()
    );
    param_schema("answers_json", &description)
}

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

pub(super) fn register(routes: &mut Registrar) {
    routes.custom(
        "match_start",
        MATCH_START_DESCRIPTION,
        match_start_schema(),
        |ctx, args| {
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
        },
    );

    routes.custom("match_step", "Advance live match by up to N minutes. Stops early at half time, before a penalty shootout, at full time, and at the minute your own side has a player sent off or seriously injured, so fewer minutes may pass than requested; the response says how many did, whom you lost and what you can do. Refused while nobody is in your goal.",
        build_schema(&[("minutes", "integer", "Number of minutes to advance")], &["minutes"]),
        |ctx, args| {
            let minutes = parameter!(match_minutes(args));
            match tools_impl::live_match::match_step(ctx, minutes) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        });

    routes.custom(
        "match_command",
        "Apply a tactical command during a live match (substitution, formation change, etc.). \
         If your side loses its goalkeeper, match_step is refused until somebody is in goal: \
         substitute a reserve goalkeeper on, or put an outfield player there with PutInGoal",
        build_schema(
            &[(
                "command_json",
                "string",
                "Match command as JSON (see engine MatchCommand type)",
            )],
            &["command_json"],
        ),
        |ctx, args| {
            let command_json = match require_string_param(args, "command_json") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::live_match::match_command(ctx, command_json) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        },
    );

    routes.simple(
        "match_snapshot",
        "Get current live match state without advancing time: score, phase, possession, and who is \
         off the pitch and why",
        tools_impl::live_match::match_snapshot
    );
}

pub(super) fn register_shootout_and_finish(routes: &mut Registrar) {
    routes.custom(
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
        |ctx, args| {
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

    routes.simple(
        "match_finish",
        "Finish the live match, apply results, and clean up",
        tools_impl::live_match::match_finish,
    );
}

pub(super) fn register_talks(routes: &mut Registrar) {
    routes.custom(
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
        |ctx, args| {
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

    // The game supplies the team and score so the caller cannot invent them.
    routes.custom("match_press_conference", "Submit press conference answers after a match, once per match (team and score derived from game state)",
        press_conference_schema(),
        |ctx, args| {
            let answers_json = match require_string_param(args, "answers_json") { Ok(v) => v, Err(e) => return Ok(e) };
            match tools_impl::live_match::match_press_conference(ctx, answers_json) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        });
}

pub(super) const CATALOG: &[CatalogEntry] = &[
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
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Given the match_start schema, when I read either ID, then it points to info_fixtures.
    #[test]
    fn both_match_start_ids_point_to_the_fixture_list() {
        let schema = match_start_schema();
        for id in ["competition_id", "fixture_id"] {
            let description = schema["properties"][id]["description"].as_str().unwrap();
            assert!(description.contains("info_fixtures"), "{description}");
        }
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
}
