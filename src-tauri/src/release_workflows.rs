//! What the release workflows do around the build, read as GitHub reads them (YAML).
//!
//! The Windows bundler downloads WiX and NSIS into `%LOCALAPPDATA%\tauri` on a runner that starts
//! empty, and on 1 Dec 2026 the NSIS download came back as something other than the zip twice
//! ("hash mismatch of downloaded file"), so two nightlies lost Windows. A run that failed or was
//! cancelled also left a draft holding only the platforms that finished, at the top of the
//! Releases page.

use serde_yaml::Value;

fn parsed(name: &str) -> Value {
    serde_yaml::from_str(&crate::workflow_yaml::workflow(name)).expect("the workflow is YAML")
}

fn job_steps<'a>(workflow: &'a Value, job: &str) -> &'a [Value] {
    workflow["jobs"][job]["steps"]
        .as_sequence()
        .unwrap_or_else(|| panic!("job {job} has steps"))
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn position(steps: &[Value], what: &str, matches: impl Fn(&Value) -> bool) -> usize {
    steps
        .iter()
        .position(matches)
        .unwrap_or_else(|| panic!("no step {what}"))
}

fn needs(job: &Value) -> Vec<&str> {
    job["needs"]
        .as_sequence()
        .expect("needs is a list")
        .iter()
        .map(text)
        .collect()
}

/// Given a release workflow's publish job
/// When its steps are read
/// Then, on Windows and before tauri-action, the bundler's tools folder is restored from a cache
///      keyed on the Tauri CLI version, and on a cache miss the tools are fetched by the tested
///      script, whose failure does not fail the job (the bundler still downloads them itself).
fn assert_windows_bundler_tools_are_ready(file: &str, job: &str) {
    let workflow = parsed(file);
    let steps = job_steps(&workflow, job);
    let action = position(steps, "runs tauri-action", |step| {
        text(&step["uses"]).starts_with("tauri-apps/tauri-action@")
    });
    let version = position(steps, "reads the Tauri CLI version", |step| {
        text(&step["id"]) == "tauri_cli"
    });
    let cache = position(steps, "restores the tools cache", |step| {
        text(&step["uses"]).starts_with("actions/cache@")
    });
    let fetch = position(steps, "fetches the tools", |step| {
        text(&step["run"]).contains("scripts/fetch-windows-bundler-tools.sh")
    });
    let install = position(steps, "installs the frontend", |step| {
        text(&step["run"]).trim() == "npm ci"
    });

    assert!(install < version, "{file}: the CLI is read after npm ci");
    assert!(
        version < cache && cache < fetch && fetch < action,
        "{file}: order"
    );
    for step in [version, cache, fetch] {
        let condition = text(&steps[step]["if"]);
        assert!(condition.contains("windows-latest"), "{file}: {condition}");
    }
    let cached = &steps[cache];
    assert_eq!(text(&cached["id"]), "bundler_tools", "{file}");
    let path = text(&cached["with"]["path"]);
    assert_eq!(path, "~/AppData/Local/tauri", "{file}");
    let key = text(&cached["with"]["key"]);
    assert!(
        key.contains("steps.tauri_cli.outputs.version"),
        "{file}: {key}"
    );
    let fetched = &steps[fetch];
    assert!(
        text(&fetched["if"]).contains("steps.bundler_tools.outputs.cache-hit != 'true'"),
        "{file}: only on a cache miss"
    );
    assert_eq!(fetched["continue-on-error"].as_bool(), Some(true), "{file}");
    assert!(
        text(&fetched["run"]).contains("~/AppData/Local/tauri")
            || text(&fetched["run"]).contains("$HOME/AppData/Local/tauri"),
        "{file}: fetches into the cached folder"
    );
    assert!(
        fetched["env"]["GH_TOKEN"].as_str().is_some(),
        "{file}: downloads authenticated"
    );
}

#[test]
fn the_nightly_readies_the_windows_bundler_tools() {
    assert_windows_bundler_tools_are_ready("nightly-tauri-action.yml", "publish-tauri-nightly");
}

#[test]
fn the_stable_release_readies_the_windows_bundler_tools() {
    assert_windows_bundler_tools_are_ready("tauri-action.yml", "publish-tauri");
}

/// Given a nightly run whose platforms did not all finish (one failed, a newer push cancelled the
/// run, or the published set was found incomplete)
/// When the workflow ends
/// Then a job deletes that run's draft through the tested script, and only then: never after
///      success, and never without the prepared tag.
#[test]
fn an_unfinished_nightly_discards_its_draft() {
    let workflow = parsed("nightly-tauri-action.yml");
    let job = &workflow["jobs"]["discard-unfinished-nightly"];

    assert_eq!(
        needs(job),
        vec![
            "prepare-nightly",
            "publish-tauri-nightly",
            "finalize-nightly"
        ]
    );
    let condition = text(&job["if"]);
    for part in [
        "always()",
        "needs.prepare-nightly.result == 'success'",
        "needs.publish-tauri-nightly.result == 'failure'",
        "needs.publish-tauri-nightly.result == 'cancelled'",
        "needs.finalize-nightly.result == 'failure'",
    ] {
        assert!(condition.contains(part), "missing `{part}` in: {condition}");
    }
    let step = job_steps(&workflow, "discard-unfinished-nightly")
        .iter()
        .find(|step| text(&step["run"]).contains("scripts/discard-unfinished-nightly.sh"))
        .expect("a step runs the tested cleanup script");
    assert_eq!(
        text(&step["env"]["RELEASE_TAG"]),
        "${{ needs.prepare-nightly.outputs.tag }}"
    );
}

/// Given a nightly whose earlier draft was discarded and whose failed platform was then re-run
/// alone ("Re-run failed jobs" reuses the legs that passed)
/// When finalize-nightly runs
/// Then it checks that every platform's assets are on the release before it publishes, so a
///      Windows-only release is never made public.
#[test]
fn a_nightly_is_published_only_with_every_platform() {
    let workflow = parsed("nightly-tauri-action.yml");
    let steps = job_steps(&workflow, "finalize-nightly");
    let publish = position(steps, "publishes the release", |step| {
        text(&step["run"]).contains("--draft=false")
    });
    let run = text(&steps[publish]["run"]);
    let check = run
        .find("scripts/check-nightly-assets.sh")
        .expect("the asset check runs in the publishing step");
    let edit = run.find("gh release edit").expect("the publish command");

    assert!(check < edit, "the assets are checked before publishing");
}
