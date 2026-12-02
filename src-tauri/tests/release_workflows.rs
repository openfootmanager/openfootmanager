//! What the release workflows do around the build, read as GitHub reads them (YAML).
//!
//! The Windows bundler downloads WiX and NSIS into `%LOCALAPPDATA%\tauri` on a runner that starts
//! empty, and on 1 Dec 2026 the NSIS download came back as something other than the zip twice
//! ("hash mismatch of downloaded file"), so two nightlies lost Windows. And a run that fails or is
//! cancelled left a draft holding only the platforms that finished, at the top of the Releases page.

use std::path::Path;

use serde_yaml::Value;

fn workflow(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../.github/workflows")
        .join(name);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{} must exist: {error}", path.display()));
    serde_yaml::from_str(&text).expect("the workflow is YAML")
}

fn job_steps<'a>(workflow: &'a Value, job: &str) -> &'a [Value] {
    workflow["jobs"][job]["steps"]
        .as_sequence()
        .unwrap_or_else(|| panic!("job {job} has steps"))
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn uses<'a>(step: &'a Value) -> &'a str {
    text(&step["uses"])
}

/// Given a release workflow's publish job
/// When its steps are read
/// Then the Windows bundler's tools folder is restored from a cache keyed on the Tauri CLI
///      version before tauri-action runs, so a warm run downloads neither WiX nor NSIS.
fn assert_windows_bundler_tools_are_cached(file: &str, job: &str) {
    let workflow = workflow(file);
    let steps = job_steps(&workflow, job);
    let action = steps
        .iter()
        .position(|step| uses(step).starts_with("tauri-apps/tauri-action@"))
        .expect("a tauri-action step");
    let cache = steps
        .iter()
        .position(|step| uses(step).starts_with("actions/cache@"))
        .unwrap_or_else(|| panic!("{file}: no cache step for the Windows bundler's tools"));

    assert!(
        cache < action,
        "{file}: the tools cache must come before tauri-action"
    );
    let step = &steps[cache];
    assert!(
        text(&step["if"]).contains("windows-latest"),
        "{file}: Windows only"
    );
    let path = text(&step["with"]["path"]);
    assert!(
        path.contains("AppData") && path.contains("tauri"),
        "{file}: {path}"
    );
    let key = text(&step["with"]["key"]);
    assert!(
        key.contains("steps.tauri_cli.outputs.version"),
        "{file}: {key}"
    );
    let version = steps
        .iter()
        .position(|step| text(&step["id"]) == "tauri_cli")
        .unwrap_or_else(|| panic!("{file}: no step reads the Tauri CLI version"));
    assert!(
        version < cache,
        "{file}: the version is read before the cache step"
    );
}

#[test]
fn the_nightly_caches_the_windows_bundler_tools() {
    assert_windows_bundler_tools_are_cached("nightly-tauri-action.yml", "publish-tauri-nightly");
}

#[test]
fn the_stable_release_caches_the_windows_bundler_tools() {
    assert_windows_bundler_tools_are_cached("tauri-action.yml", "publish-tauri");
}

/// Given a nightly run whose platforms did not all finish (one failed, or a newer push
/// cancelled the run)
/// When the workflow ends
/// Then a job deletes that run's draft release through the tested script, and only then: it
///      runs after failure or cancellation (always()), never after success, and never without
///      the prepared tag.
#[test]
fn an_unfinished_nightly_discards_its_draft() {
    let workflow = workflow("nightly-tauri-action.yml");
    let job = &workflow["jobs"]["discard-unfinished-nightly"];

    let needs: Vec<&str> = job["needs"]
        .as_sequence()
        .expect("needs is a list")
        .iter()
        .map(text)
        .collect();
    assert_eq!(needs, vec!["prepare-nightly", "publish-tauri-nightly"]);
    let condition = text(&job["if"]);
    for part in [
        "always()",
        "needs.prepare-nightly.result == 'success'",
        "needs.publish-tauri-nightly.result == 'failure'",
        "needs.publish-tauri-nightly.result == 'cancelled'",
    ] {
        assert!(condition.contains(part), "missing `{part}` in: {condition}");
    }
    assert!(!condition.contains("== 'success' ||"), "{condition}");
    let step = job_steps(&workflow, "discard-unfinished-nightly")
        .iter()
        .find(|step| text(&step["run"]).contains("scripts/discard-unfinished-nightly.sh"))
        .expect("a step runs the tested cleanup script");
    assert_eq!(
        text(&step["env"]["RELEASE_TAG"]),
        "${{ needs.prepare-nightly.outputs.tag }}"
    );
}
