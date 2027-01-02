use crate::mcp_server::result::Failure;
use rmcp::model::CallToolResult;

/// Extract a required string parameter. Returns an error result if missing or empty.
pub(super) fn require_string_param(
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
pub(super) fn present_param<'a>(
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

pub(super) fn optional_player_ids(
    args: &Option<serde_json::Map<String, serde_json::Value>>,
) -> Result<Option<Vec<String>>, CallToolResult> {
    present_param(args, "player_ids")
        .map(|_| require_string_array_param(args, "player_ids"))
        .transpose()
}

pub(super) fn match_role_params(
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

pub(super) fn youth_search_params(
    args: &Option<serde_json::Map<String, serde_json::Value>>,
) -> Result<[Option<String>; 3], CallToolResult> {
    Ok([
        optional_text_param(args, "region")?,
        optional_text_param(args, "objective")?,
        optional_text_param(args, "target_position")?,
    ])
}

pub(super) fn match_minutes(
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
pub(super) fn optional_u64_param(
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
pub(super) fn optional_text_param(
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
pub(super) fn optional_year_param(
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
pub(super) fn optional_flag_param(
    args: &Option<serde_json::Map<String, serde_json::Value>>,
    key: &str,
) -> Result<bool, CallToolResult> {
    Ok(optional_bool_param(args, key)?.unwrap_or(false))
}

pub(super) fn optional_u32_param(
    args: &Option<serde_json::Map<String, serde_json::Value>>,
    key: &str,
) -> Result<Option<u32>, CallToolResult> {
    present_param(args, key)
        .map(|_| require_u32_param(args, key))
        .transpose()
}

pub(super) fn optional_bool_param(
    args: &Option<serde_json::Map<String, serde_json::Value>>,
    key: &str,
) -> Result<Option<bool>, CallToolResult> {
    present_param(args, key)
        .map(|_| require_bool_param(args, key))
        .transpose()
}

/// Extract a required u64 parameter. Returns an error result if missing.
pub(super) fn require_u64_param(
    args: &Option<serde_json::Map<String, serde_json::Value>>,
    key: &str,
) -> Result<u64, CallToolResult> {
    require_with(args, key, "must be a non-negative integer", |value| {
        value.as_u64()
    })
}

/// Extract a required u32 parameter. Returns an error result if missing or out of range.
pub(super) fn require_u32_param(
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
pub(super) fn require_i64_param(
    args: &Option<serde_json::Map<String, serde_json::Value>>,
    key: &str,
) -> Result<i64, CallToolResult> {
    require_with(args, key, "must be an integer", |value| value.as_i64())
}

pub(super) fn match_start_fixture_index(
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
pub(super) fn require_string_array_param(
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
pub(super) fn require_bool_param(
    args: &Option<serde_json::Map<String, serde_json::Value>>,
    key: &str,
) -> Result<bool, CallToolResult> {
    require_with(args, key, "must be a boolean", |value| value.as_bool())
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
}
