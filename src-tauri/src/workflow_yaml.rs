//! Reading the release workflows in tests, as GitHub reads them: YAML, so a comment is never
//! mistaken for a setting. Shared by the tests that pin what the workflows hand the build (#1481's
//! nightly overlay, #1487's build identity).

use serde_yaml::Value;

/// The text of a workflow under `.github/workflows`.
pub(crate) fn workflow(name: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../.github/workflows")
        .join(name);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{} must exist: {error}", path.display()))
}

/// Every tauri-action step in a workflow.
pub(crate) fn tauri_action_steps(workflow_yaml: &str) -> Vec<Value> {
    let workflow: Value = serde_yaml::from_str(workflow_yaml).expect("the workflow is YAML");
    let Some(jobs) = workflow.get("jobs").and_then(Value::as_mapping) else {
        return Vec::new();
    };
    jobs.values()
        .filter_map(|job| job.get("steps")?.as_sequence())
        .flatten()
        .filter(|step| {
            step.get("uses")
                .and_then(Value::as_str)
                .is_some_and(|uses| uses.starts_with("tauri-apps/tauri-action@"))
        })
        .cloned()
        .collect()
}

/// A string-valued key under a step's `env:`, if it has one.
pub(crate) fn step_env(step: &Value, key: &str) -> Option<String> {
    step.get("env")?.get(key)?.as_str().map(str::to_owned)
}
