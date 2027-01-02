use std::sync::Arc;

/// Default empty input schema for tools with no parameters.
pub(super) fn empty_input_schema() -> Arc<serde_json::Map<String, serde_json::Value>> {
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

pub(super) fn param_schema(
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
pub(super) fn player_id_schema() -> Arc<serde_json::Map<String, serde_json::Value>> {
    param_schema("player_id", "Player entity ID")
}

/// Schema for tools taking a single `message_id` parameter.
pub(super) fn message_id_schema() -> Arc<serde_json::Map<String, serde_json::Value>> {
    param_schema("message_id", "Message entity ID")
}

/// Build a JSON object schema from a list of (name, type, description, required) tuples.
pub(super) fn build_schema(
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

pub(super) fn staff_id_schema() -> Arc<serde_json::Map<String, serde_json::Value>> {
    param_schema("staff_id", "Staff member entity ID")
}

pub(super) fn team_id_schema() -> Arc<serde_json::Map<String, serde_json::Value>> {
    param_schema("team_id", "Team entity ID")
}

pub(super) fn save_id_schema() -> Arc<serde_json::Map<String, serde_json::Value>> {
    param_schema("save_id", "Save ID to load")
}

pub(super) fn assignment_id_schema() -> Arc<serde_json::Map<String, serde_json::Value>> {
    param_schema("assignment_id", "Scouting assignment ID")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Given a tool with no inputs, when listed, then both empty fields remain explicit.
    #[test]
    fn an_empty_input_schema_lists_no_properties_or_requirements() {
        assert_eq!(
            *empty_input_schema(),
            serde_json::json!({
                "type": "object", "properties": {}, "required": []
            })
            .as_object()
            .unwrap()
            .clone()
        );
    }

    /// Given a single ID, when described, then the same key is required as a string.
    #[test]
    fn a_single_id_schema_requires_the_named_string() {
        let schema = param_schema("team_id", "Club ID");
        assert_eq!(schema["required"], serde_json::json!(["team_id"]));
        assert_eq!(
            schema["properties"],
            serde_json::json!({
                "team_id": { "type": "string", "description": "Club ID" }
            })
        );
    }
}
