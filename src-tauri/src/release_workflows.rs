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

/// Given a run whose release did not finish (a platform failed or never got a runner, the run was
/// cancelled, or the published set was found incomplete)
/// When the workflow ends
/// Then its draft is discarded by id through the tested script, and only then: whatever result
///      GitHub gives, anything short of a published nightly counts as unfinished. The job itself
///      runs whatever became of the jobs before it, and logs the results it decides on (#1602):
///      the condition is on the delete step, not the job.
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
    assert_eq!(text(&job["if"]), "${{ always() }}");
    let step = releases_command(&workflow, "discard-unfinished-nightly", "discard");
    assert_eq!(
        text(&step["if"]),
        "${{ needs.create-nightly-draft.result == 'success' && needs.finalize-nightly.result != 'success' }}"
    );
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

// ---- The updater (#583, slice C) -------------------------------------------------------------

const STABLE: &str = "tauri-action.yml";
const UPDATER_SCRIPT: &str = ".github/scripts/updater-release.mjs";
const RELEASE_OVERLAY_ARG: &str = "--config src-tauri/tauri.release.conf.json";
const PRIVATE_KEY: &str = "${{ secrets.TAURI_SIGNING_PRIVATE_KEY }}";
const PRIVATE_KEY_PASSWORD: &str = "${{ secrets.TAURI_SIGNING_PRIVATE_KEY_PASSWORD }}";

/// The step of the job that calls `updater-release.mjs <command>`, and its index.
fn updater_command<'a>(workflow: &'a Value, job: &str, command: &str) -> (usize, &'a Value) {
    let call = format!("{UPDATER_SCRIPT} {command}");
    let steps = job_steps(workflow, job);
    let index = position(steps, &format!("in {job} running `{call}`"), |step| {
        text(&step["run"]).contains(&call)
    });
    (index, &steps[index])
}

fn tauri_action(steps: &[Value]) -> usize {
    position(steps, "runs tauri-action", |step| {
        text(&step["uses"]).starts_with("tauri-apps/tauri-action@")
    })
}

/// Whether this part of a workflow hands over the private key, its password, or every secret at
/// once. Any mention of the key's name counts, in any spacing or case, except the plan step's
/// exact question `secrets.TAURI_SIGNING_PRIVATE_KEY != ''`, which yields only whether it is set.
/// Any `secrets[...]` counts too (a bracketed name can be built from anything), and so do
/// `toJSON(secrets)` and `secrets.*`. Each key and value is read as parsed, so YAML quoting never
/// changes what is compared.
fn holds_the_private_key(part: &Value) -> bool {
    const ASKS_IF_SET: &str = "secrets.tauri_signing_private_key!=''";
    let mut texts = Vec::new();
    collect_text(part, &mut texts);
    texts.iter().any(|text| {
        let text: String = text
            .chars()
            .filter(|character| !character.is_whitespace())
            .collect::<String>()
            .to_lowercase()
            .replace(ASKS_IF_SET, "");
        [
            "tauri_signing_private_key",
            "secrets[",
            "tojson(secrets)",
            "secrets.*",
        ]
        .iter()
        .any(|needle| text.contains(needle))
    })
}

/// Every mapping key and scalar inside `part`, as text.
fn collect_text(part: &Value, texts: &mut Vec<String>) {
    match part {
        Value::String(text) => texts.push(text.clone()),
        Value::Sequence(items) => items.iter().for_each(|item| collect_text(item, texts)),
        Value::Mapping(entries) => {
            for (key, value) in entries {
                collect_text(key, texts);
                collect_text(value, texts);
            }
        }
        Value::Tagged(tagged) => collect_text(&tagged.value, texts),
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

/// Given the ways a workflow can write a secret into a step
/// When each is checked for the private key
/// Then the dot form (any spacing or case), the bracket form, `format()`, a fallback, any
///      comparison but the plan's, every secret at once and the password are all caught, and only
///      the plan's exact question, whether the key is set, is not.
#[test]
fn every_way_of_naming_the_private_key_is_caught() {
    let part = |yaml: &str| -> Value { serde_yaml::from_str(yaml).expect("a fixture parses") };
    for holds in [
        "KEY: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY }}",
        "KEY: ${{secrets.TAURI_SIGNING_PRIVATE_KEY}}",
        "KEY: ${{ secrets.tauri_signing_private_key }}",
        "KEY: ${{ secrets['TAURI_SIGNING_PRIVATE_KEY'] }}",
        "KEY: ${{ secrets[\"TAURI_SIGNING_PRIVATE_KEY\"] }}",
        "KEY: ${{ format('{0}', secrets.TAURI_SIGNING_PRIVATE_KEY) }}",
        "KEY: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY || '' }}",
        "STARTS: ${{ startsWith(secrets.TAURI_SIGNING_PRIVATE_KEY, 'dW50') }}",
        "GUESS: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY == 'dW50cnVzdGVk' }}",
        "ALL: ${{ toJSON(secrets) }}",
        "ALL: ${{ join(secrets.*, ',') }}",
        "PASS: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY_PASSWORD }}",
        "run: echo \"$TAURI_SIGNING_PRIVATE_KEY\"",
    ] {
        assert!(holds_the_private_key(&part(holds)), "missed: {holds}");
    }
    assert!(!holds_the_private_key(&part(
        "HAS_SIGNING_KEY: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY != '' }}"
    )));
}

/// Given a job that calls a reusable workflow with `secrets: inherit`, and one that names the key
///      in its own `secrets`
/// When the workflow is searched for holders of the private key
/// Then both jobs are named: either hands the key to a workflow this test never reads.
#[test]
fn a_job_passing_secrets_on_holds_the_private_key() {
    let workflow: Value = serde_yaml::from_str(
        "jobs:
           verify:
             uses: ./.github/workflows/build-check.yml
             secrets: inherit
           check:
             uses: ./.github/workflows/build-check.yml
             secrets:
               key: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY }}
           build:
             steps:
               - run: echo building",
    )
    .expect("a fixture parses");

    assert_eq!(
        steps_holding_the_private_key(&workflow),
        ["verify/secrets", "check/secrets"]
    );
}

/// Every place in the workflow that hands over the private signing key or its password: a step as
/// `job/step-index`, a job's own `env` as `job/env`, a job's `secrets` as `job/secrets`, and the
/// workflow's `env` as `env`.
fn steps_holding_the_private_key(workflow: &Value) -> Vec<String> {
    let mut holders = Vec::new();
    if holds_the_private_key(&workflow["env"]) {
        holders.push(String::from("env"));
    }
    for (job, body) in workflow["jobs"].as_mapping().expect("jobs") {
        if holds_the_private_key(&body["env"]) {
            holders.push(format!("{}/env", text(job)));
        }
        // A reusable workflow called with `secrets: inherit` receives the key too.
        if body["secrets"].as_str() == Some("inherit") || holds_the_private_key(&body["secrets"]) {
            holders.push(format!("{}/secrets", text(job)));
        }
        let Some(steps) = body["steps"].as_sequence() else {
            continue;
        };
        for (index, step) in steps.iter().enumerate() {
            if holds_the_private_key(step) {
                holders.push(format!("{}/{index}", text(job)));
            }
        }
    }
    holders
}

/// Given a release workflow's publish job
/// When its build step and the steps before it are read
/// Then the tested script plans signing from the committed public key and whether the secret is
///      set (never the secret itself) and writes the build's overlay; tauri-action builds with
///      that overlay, holds the only copy of the private key and password, and uploads no
///      `latest.json` of its own: each leg's merge-and-reupload races the others (tauri-action
///      v1.0.0 src/upload-version-json.ts), so finalize builds the feed once.
fn assert_the_build_is_signed_by_plan(file: &str, job: &str, channel: &str) {
    let workflow = parsed(file);
    let steps = job_steps(&workflow, job);
    let action = tauri_action(steps);
    let (prepare, plan) = updater_command(&workflow, job, &format!("prepare {channel}"));

    assert!(
        prepare < action,
        "{file}: signing is planned before the build"
    );
    assert_eq!(
        text(&plan["env"]["HAS_SIGNING_KEY"]),
        "${{ secrets.TAURI_SIGNING_PRIVATE_KEY != '' }}",
        "{file}"
    );
    let build = &steps[action];
    assert_eq!(
        text(&build["env"]["TAURI_SIGNING_PRIVATE_KEY"]),
        PRIVATE_KEY,
        "{file}"
    );
    assert_eq!(
        text(&build["env"]["TAURI_SIGNING_PRIVATE_KEY_PASSWORD"]),
        PRIVATE_KEY_PASSWORD,
        "{file}"
    );
    assert_eq!(
        build["with"]["uploadUpdaterJson"].as_bool(),
        Some(false),
        "{file}"
    );
    // Last, so its version wins over every committed config (`--config` merges in order).
    let args = text(&build["with"]["args"]);
    assert!(
        args.trim_end().ends_with(RELEASE_OVERLAY_ARG),
        "{file}: {args}"
    );
    assert_eq!(
        steps_holding_the_private_key(&workflow),
        [format!("{job}/{action}")],
        "{file}: only tauri-action gets the private key"
    );
}

/// Given the nightly's build legs
/// When they build
/// Then signing follows the plan and only tauri-action holds the private key.
#[test]
fn the_nightly_is_signed_by_plan() {
    assert_the_build_is_signed_by_plan(NIGHTLY, "publish-tauri-nightly", "nightly");
}

/// Given the stable release's build legs
/// When they build
/// Then signing follows the plan, which refuses a stable release with the placeholder key, and
///      only tauri-action holds the private key.
#[test]
fn the_stable_release_is_signed_by_plan() {
    assert_the_build_is_signed_by_plan(STABLE, "publish-tauri", "stable");
}

/// Given a nightly about to be built
/// When prepare-nightly resolves its metadata
/// Then the tested script gives it the app version `<base>-nightly.<run>`, and every leg's plan
///      receives that one value, so all platforms carry the same version and each run ranks above
///      the one before (#583, C3).
#[test]
fn every_nightly_leg_builds_this_runs_version() {
    let workflow = parsed(NIGHTLY);
    let (_, version) = updater_command(&workflow, "prepare-nightly", "nightly-version");

    assert_eq!(text(&version["id"]), "app_version");
    assert_eq!(
        text(&workflow["jobs"]["prepare-nightly"]["outputs"]["app_version"]),
        "${{ steps.app_version.outputs.app_version }}"
    );
    let (_, plan) = updater_command(&workflow, "publish-tauri-nightly", "prepare nightly");
    assert_eq!(
        text(&plan["env"]["APP_VERSION"]),
        "${{ needs.prepare-nightly.outputs.app_version }}"
    );
}

fn matrix_entry<'a>(workflow: &'a Value, job: &str, platform: &str) -> &'a Value {
    workflow["jobs"][job]["strategy"]["matrix"]["include"]
        .as_sequence()
        .expect("a matrix include list")
        .iter()
        .find(|entry| text(&entry["platform"]) == platform)
        .unwrap_or_else(|| panic!("{job} has a {platform} leg"))
}

fn matrix_args<'a>(workflow: &'a Value, job: &str, platform: &str) -> &'a str {
    text(&matrix_entry(workflow, job, platform)["args"])
}

fn assert_native_mac_builds(file: &str, job: &str) {
    let workflow = parsed(file);
    assert_eq!(
        text(&workflow["jobs"][job]["runs-on"]),
        "${{ matrix.platform }}"
    );
    for (platform, target) in [
        ("macos-15-intel", "x86_64-apple-darwin"),
        ("macos-latest", "aarch64-apple-darwin"),
    ] {
        assert_eq!(
            text(&matrix_entry(&workflow, job, platform)["target"]),
            target,
            "{file}"
        );
    }
    let steps = job_steps(&workflow, job);
    let rust = position(steps, "installs Rust", |step| {
        text(&step["uses"]).starts_with("dtolnay/rust-toolchain@")
    });
    assert_eq!(
        text(&steps[rust]["with"]["targets"]),
        "${{ matrix.target }}"
    );
    let args = text(&steps[tauri_action(steps)]["with"]["args"]);
    assert!(
        args.starts_with(
            "${{ matrix.target && format('--target {0}', matrix.target) || matrix.args }} "
        ),
        "{file}: {args}"
    );
}

/// Given a nightly, when the Mac builds start, then each machine builds its own Rust target.
#[test]
fn the_nightly_builds_for_intel_on_an_intel_mac() {
    assert_native_mac_builds(NIGHTLY, "publish-tauri-nightly");
}

/// Given a stable release, when the Mac builds start, then each machine builds its own Rust target.
#[test]
fn the_stable_release_builds_for_intel_on_an_intel_mac() {
    assert_native_mac_builds(STABLE, "publish-tauri");
}

/// Given a nightly's pre-release version, which the MSI bundler refuses (tauri-bundler
/// windows/msi `convert_version`)
/// When the Windows legs build
/// Then the nightly builds the NSIS installer only, and the stable release still builds both.
#[test]
fn windows_nightlies_ship_the_nsis_installer_only() {
    let nightly = parsed(NIGHTLY);
    let stable = parsed(STABLE);

    assert!(
        matrix_args(&nightly, "publish-tauri-nightly", "windows-latest").contains("--bundles nsis")
    );
    assert!(!matrix_args(&stable, "publish-tauri", "windows-latest").contains("--bundles"));
}

/// Given every nightly leg finished
/// When finalize-nightly runs
/// Then the feed is built and checked onto the draft before it is published, and the nightly
///      feed moves to it only after: a feed moved first would point at files not yet public. The
///      move is the job's last step, so a refused move cannot cost the nightly its manifest.
#[test]
fn the_nightly_feed_moves_only_to_a_published_nightly() {
    let workflow = parsed(NIGHTLY);
    let (feed, feed_step) = updater_command(&workflow, "finalize-nightly", "feed nightly");
    let steps = job_steps(&workflow, "finalize-nightly");
    let publish = position(steps, "publishes the draft", |step| {
        text(&step["run"]).contains(&format!("{RELEASES_SCRIPT} publish"))
    });
    let (promote, promote_step) =
        updater_command(&workflow, "finalize-nightly", "promote-nightly-feed");

    assert!(
        feed < publish && publish < promote,
        "feed, publish, promote"
    );
    assert_eq!(promote, steps.len() - 1, "moving the feed is the last step");
    for step in [feed_step, promote_step] {
        assert!(text(&step["run"]).contains("needs.create-nightly-draft.outputs.release_id"));
    }
    assert_eq!(
        text(&feed_step["env"]["APP_VERSION"]),
        "${{ needs.prepare-nightly.outputs.app_version }}"
    );
}

/// Given every stable leg finished
/// When finalize-stable runs
/// Then the feed is built and checked onto the draft before the release is published, so a
///      stable build never finds the newest release without its latest.json.
#[test]
fn the_stable_feed_is_on_the_release_before_it_is_published() {
    let workflow = parsed(STABLE);
    let (feed, _) = updater_command(&workflow, "finalize-stable", "feed stable");
    let steps = job_steps(&workflow, "finalize-stable");
    let publish = position(steps, "publishes the release", |step| {
        text(&step["run"]).contains("gh release edit")
    });

    assert!(feed < publish);
}

const RETRY: &str = "retry-nightly.yml";

/// Given the two release workflows, when a run completes, then only the nightly triggers a retry.
#[test]
fn only_a_completed_nightly_can_trigger_the_retry() {
    let workflow = parsed(RETRY);
    let trigger: Value = serde_yaml::from_str(
        "workflow_run:
           workflows: [publish-nightly]
           types: [completed]",
    )
    .expect("a workflow trigger");
    assert_eq!(workflow["on"], trigger);
    assert_eq!(text(&parsed(NIGHTLY)["name"]), "publish-nightly");
    assert_ne!(text(&parsed(STABLE)["name"]), "publish-nightly");
}

/// Given the retry script matches the job id followed by matrix values, when GitHub names
/// the builds, then a custom name cannot hide them from the script.
#[test]
fn nightly_builds_keep_the_name_the_retry_looks_for() {
    let workflow = parsed(NIGHTLY);
    let build = &workflow["jobs"]["publish-tauri-nightly"];
    assert!(build["strategy"]["matrix"]["include"].is_sequence());
    assert!(build.get("name").is_none());
}

/// Given a fork, when a nightly fails, then the job with write access cannot run there.
#[test]
fn only_the_main_repository_can_retry_a_nightly() {
    let workflow = parsed(RETRY);
    let jobs = workflow["jobs"].as_mapping().expect("retry jobs");
    assert_eq!(jobs.len(), 1);
    assert_eq!(
        text(&workflow["jobs"]["retry"]["if"]),
        "github.repository == 'openfootmanager/openfootmanager' && github.event.workflow_run.conclusion == 'failure'"
    );
}

/// Given the retry job, when it waits for a machine, then time and token access are limited.
#[test]
fn the_retry_can_only_read_contents_and_manage_actions() {
    let workflow = parsed(RETRY);
    let job = &workflow["jobs"]["retry"];
    let permissions: Value =
        serde_yaml::from_str("contents: read\nactions: write").expect("permissions");
    assert_eq!(job["permissions"], permissions);
    assert_eq!(job["timeout-minutes"].as_u64(), Some(15));
}

/// Given a manual nightly on another branch, when the retry runs, then only the default
/// branch supplies code and the run id and attempt reach that code through the environment.
#[test]
fn the_retry_runs_only_the_default_branch_script() {
    let workflow = parsed(RETRY);
    let steps = job_steps(&workflow, "retry");
    assert_eq!(steps.len(), 2);
    let checkout = &steps[0];
    let pin = text(&checkout["uses"])
        .strip_prefix("actions/checkout@")
        .expect("checkout");
    assert!(pin.len() == 40 && pin.bytes().all(|byte| byte.is_ascii_hexdigit()));
    let inputs = &checkout["with"];
    assert!(inputs.get("repository").is_none());
    assert_eq!(text(&inputs["ref"]), "${{ github.sha }}");
    assert_eq!(inputs["persist-credentials"].as_bool(), Some(false));

    let command = &steps[1];
    assert_eq!(
        text(&command["run"]),
        "node .github/scripts/retry-nightly.mjs"
    );
    let env = &command["env"];
    assert_eq!(text(&env["GH_TOKEN"]), "${{ secrets.GITHUB_TOKEN }}");
    assert_eq!(
        text(&env["NIGHTLY_RUN_ID"]),
        "${{ github.event.workflow_run.id }}"
    );
    assert_eq!(
        text(&env["NIGHTLY_RUN_ATTEMPT"]),
        "${{ github.event.workflow_run.run_attempt }}"
    );
}

/// Given a stable release, when a build fails, then the workflow has no automatic retry.
#[test]
fn the_stable_workflow_never_retries_itself() {
    let workflow = parsed(STABLE);
    assert!(workflow["on"].get("workflow_run").is_none());
    for job in workflow["jobs"].as_mapping().expect("stable jobs").values() {
        assert_ne!(text(&job["permissions"]["actions"]), "write");
    }
    let mut jobs = Vec::new();
    collect_text(&workflow["jobs"], &mut jobs);
    for value in jobs {
        for retry in ["retry-nightly", "gh run rerun", "/rerun"] {
            assert!(!value.contains(retry), "{value}");
        }
    }
}
