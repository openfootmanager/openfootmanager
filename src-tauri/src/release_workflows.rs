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

/// Given the nightly's Windows leg, which once failed on a single unauthenticated NSIS download
/// When its steps are read
/// Then after npm ci it reads the Tauri CLI version, restores the bundler's tools from a cache
///      keyed on it, and on a miss fetches them authenticated and hash-checked, all before
///      tauri-action runs.
#[test]
fn the_nightly_readies_the_windows_bundler_tools() {
    assert_windows_bundler_tools_are_ready("nightly-tauri-action.yml", "publish-tauri-nightly");
}

/// Given the stable release's Windows leg, which bundles with the same tools
/// When its steps are read
/// Then it readies them the same way: cached on the CLI version, fetched authenticated and
///      hash-checked on a miss, before tauri-action runs.
#[test]
fn the_stable_release_readies_the_windows_bundler_tools() {
    assert_windows_bundler_tools_are_ready("tauri-action.yml", "publish-tauri");
}

const NIGHTLY: &str = "nightly-tauri-action.yml";
const RELEASES_SCRIPT: &str = ".github/scripts/nightly-releases.mjs";

/// The `run` of the job's step that calls `nightly-releases.mjs <command>`.
fn releases_command<'a>(workflow: &'a Value, job: &str, command: &str) -> &'a Value {
    let call = format!("{RELEASES_SCRIPT} {command}");
    job_steps(workflow, job)
        .iter()
        .find(|step| text(&step["run"]).contains(&call))
        .unwrap_or_else(|| panic!("job {job} runs `{call}`"))
}

/// Given the maintainer's 2 Dec 2026 ruling (one nightly a day, and only when develop moved)
/// When the nightly workflow's triggers are read
/// Then it runs at 03:00 UTC and on demand, never on a push, and never cancels a running build.
#[test]
fn the_nightly_builds_once_a_day() {
    let workflow = parsed(NIGHTLY);
    let on = &workflow["on"];

    assert_eq!(text(&on["schedule"][0]["cron"]), "0 3 * * *");
    assert!(
        on.get("workflow_dispatch").is_some(),
        "kept for manual runs"
    );
    assert!(on.get("push").is_none(), "no build per push");
    assert_eq!(
        workflow["concurrency"]["cancel-in-progress"].as_bool(),
        Some(false)
    );
}

/// Given the scheduled run
/// When develop has not moved since the last published nightly
/// Then prepare-nightly says so through the tested script and nothing downstream runs; a
///      manual run always builds.
#[test]
fn the_schedule_builds_only_when_develop_moved() {
    let workflow = parsed(NIGHTLY);
    let step = releases_command(&workflow, "prepare-nightly", "should-build");

    assert!(text(&step["if"]).contains("github.event_name == 'schedule'"));
    let build = text(&workflow["jobs"]["prepare-nightly"]["outputs"]["build"]);
    assert!(
        build.contains("steps.should_build.outputs.build"),
        "{build}"
    );
    assert!(build.contains("'true'"), "{build}");
    assert!(text(&workflow["jobs"]["verify"]["if"])
        .contains("needs.prepare-nightly.outputs.build == 'true'"));
}

/// Given the matrix legs finishing at the same moment
/// When each uploads its installers
/// Then each uploads to the one draft made before any leg started, by id: tauri-action gets only
///      that releaseId (with no tagName it can never create a release, tauri-action v1.0.0
///      src/index.ts), and each leg first checks the release is still a draft.
#[test]
fn every_platform_uploads_to_the_one_draft() {
    let workflow = parsed(NIGHTLY);
    let draft = &workflow["jobs"]["create-nightly-draft"];
    assert_eq!(needs(draft), vec!["prepare-nightly", "verify"]);
    let create = releases_command(&workflow, "create-nightly-draft", "create-draft");
    assert_eq!(text(&create["id"]), "draft");
    assert_eq!(
        text(&draft["outputs"]["release_id"]),
        "${{ steps.draft.outputs.release_id }}"
    );

    let publish = &workflow["jobs"]["publish-tauri-nightly"];
    assert_eq!(
        needs(publish),
        vec!["prepare-nightly", "create-nightly-draft"]
    );
    let steps = job_steps(&workflow, "publish-tauri-nightly");
    let action = position(steps, "runs tauri-action", |step| {
        text(&step["uses"]).starts_with("tauri-apps/tauri-action@")
    });
    let inputs = &steps[action]["with"];
    assert_eq!(
        text(&inputs["releaseId"]),
        "${{ needs.create-nightly-draft.outputs.release_id }}"
    );
    for creating in [
        "tagName",
        "releaseName",
        "releaseBody",
        "releaseDraft",
        "prerelease",
    ] {
        assert!(
            inputs.get(creating).is_none(),
            "tauri-action must not get `{creating}`"
        );
    }
    let check = position(steps, "checks the draft", |step| {
        text(&step["run"]).contains(&format!("{RELEASES_SCRIPT} assert-draft"))
    });
    assert!(check < action, "the draft is checked before uploading");
}

/// Given a run whose release did not finish (a platform failed, the run was cancelled, or the
/// published set was found incomplete)
/// When the workflow ends
/// Then its draft is discarded by id through the tested script, and only then.
#[test]
fn an_unfinished_nightly_discards_its_draft() {
    let workflow = parsed(NIGHTLY);
    let job = &workflow["jobs"]["discard-unfinished-nightly"];

    assert_eq!(
        needs(job),
        vec![
            "create-nightly-draft",
            "publish-tauri-nightly",
            "finalize-nightly"
        ]
    );
    let condition = text(&job["if"]);
    for part in [
        "always()",
        "needs.create-nightly-draft.result == 'success'",
        "needs.publish-tauri-nightly.result == 'failure'",
        "needs.publish-tauri-nightly.result == 'cancelled'",
        "needs.finalize-nightly.result == 'failure'",
        "needs.finalize-nightly.result == 'cancelled'",
    ] {
        assert!(condition.contains(part), "missing `{part}` in: {condition}");
    }
    let step = releases_command(&workflow, "discard-unfinished-nightly", "discard");
    assert!(text(&step["run"]).contains("needs.create-nightly-draft.outputs.release_id"));
}

/// Given a draft every leg reported done
/// When finalize-nightly runs
/// Then it publishes that release by id through the tested script, which refuses unless every
///      platform's installers are on it.
#[test]
fn a_nightly_is_published_only_with_every_platform() {
    let workflow = parsed(NIGHTLY);
    let job = &workflow["jobs"]["finalize-nightly"];

    assert!(needs(job).contains(&"create-nightly-draft"));
    let step = releases_command(&workflow, "finalize-nightly", "publish");
    assert!(text(&step["run"]).contains("needs.create-nightly-draft.outputs.release_id"));
    let steps = job_steps(&workflow, "finalize-nightly");
    assert!(
        !steps
            .iter()
            .any(|step| text(&step["run"]).contains("gh release edit")),
        "nothing publishes by tag: a tag can name more than one release"
    );
}

/// Given a nightly just published
/// When the run ends
/// Then retention keeps the newest 30 through the tested script.
#[test]
fn the_newest_30_nightlies_are_kept() {
    let workflow = parsed(NIGHTLY);
    let job = &workflow["jobs"]["nightly-retention"];

    assert_eq!(needs(job), vec!["finalize-nightly"]);
    releases_command(&workflow, "nightly-retention", "retention");
}
