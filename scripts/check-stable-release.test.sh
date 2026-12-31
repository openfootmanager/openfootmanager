#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
node --input-type=module <<'NODE'
import assert from "node:assert/strict";
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
import test from "node:test";

const workflow = readFileSync(
  ".github/workflows/tauri-action.yml",
  "utf8",
);
const nightly = readFileSync(".github/workflows/nightly-tauri-action.yml", "utf8");
const metadataScript = nightly.split("\n  prepare-nightly:")[1]
  ?.split("\n  # The same gauntlet")[0]?.split("        run: |\n")[1]?.replace(/^ {10}/gm, "");

function checkRelease(httpStatus, body, exitCode, options = {}) {
  const directory = mkdtempSync(join(tmpdir(), "ofm-release-state-"));
  try {
    // Isolate tool lookup: a missing fixture CLI must never fall through to real GitHub.
    symlinkSync(process.execPath, join(directory, "node"));
    symlinkSync("/bin/bash", join(directory, "bash"));
    symlinkSync("/usr/bin/dirname", join(directory, "dirname"));
    if (options.midnight) {
      writeFileSync(join(directory, "date"), `#!/bin/bash
[[ "$1" == "-u" ]] || exit 1
if [[ -f "$GITHUB_OUTPUT.clock" ]]; then day=2027-01-01; else day=2026-12-31; fi
: > "$GITHUB_OUTPUT.clock"
case "$2" in
  +%F) echo "$day" ;;
  +%Y%m%d) echo "\${day//-/}" ;;
  *) exit 1 ;;
esac
`, { mode: 0o755 });
    } else {
      symlinkSync("/usr/bin/date", join(directory, "date"));
    }
    if (options.gitError) {
      writeFileSync(join(directory, "git"), "#!/nonexistent/ofm-fixture-shell\n");
      chmodSync(join(directory, "git"), 0o755);
    } else {
      symlinkSync("/usr/bin/git", join(directory, "git"));
    }
    const gh = join(directory, "gh");
    writeFileSync(gh, options.spawnError ? "#!/nonexistent/ofm-fixture-shell\n" : `#!/usr/bin/env bash
printf '%s\\n' "$@" > "$FIXTURE_ARGS"
if [[ -n "$FIXTURE_HTTP" ]]; then
  printf 'HTTP/2.0 %s\\r\\nContent-Type: application/json\\r\\n\\r\\n%s\\n' "$FIXTURE_HTTP" "$FIXTURE_BODY"
fi
exit "$FIXTURE_EXIT"
`);
    chmodSync(gh, 0o755);
    mkdirSync(join(directory, "scripts"));
    mkdirSync(join(directory, "src-tauri"));
    copyFileSync("scripts/check-release-state.sh", join(directory, "scripts/check-release-state.sh"));
    mkdirSync(join(directory, ".github/scripts"), { recursive: true });
    for (const script of ["nightly-releases.mjs", "update-nightly-history.mjs", "gh.mjs"]) {
      copyFileSync(`.github/scripts/${script}`, join(directory, ".github/scripts", script));
    }
    const config = JSON.parse(readFileSync("src-tauri/tauri.conf.json", "utf8"));
    if ("version" in options) config.version = options.version;
    writeFileSync(join(directory, "src-tauri/tauri.conf.json"), JSON.stringify(config));
    if (options.removeConfig) rmSync(join(directory, "src-tauri/tauri.conf.json"));
    const args = join(directory, "args");
    const output = join(directory, "output");
    writeFileSync(output, "");
    const env = {
      ...process.env,
      PATH: directory,
      GITHUB_REPOSITORY: options.repository ?? "fixture/project",
      FIXTURE_ARGS: args,
      FIXTURE_HTTP: String(httpStatus),
      FIXTURE_BODY: body,
      FIXTURE_EXIT: String(exitCode),
      GITHUB_SHA: "abc1234567890abcdef",
      GITHUB_OUTPUT: output,
      INPUT_RELEASE_TAG: options.releaseTag ?? "",
    };
    delete env.RELEASE_TAG;
    if ("releaseTag" in options) env.RELEASE_TAG = options.releaseTag;
    if (options.metadata) assert.ok(metadataScript, "the production metadata script must exist");
    const result = spawnSync("/bin/bash", options.metadata ? ["-c", metadataScript] : ["scripts/check-release-state.sh"], {
      cwd: directory,
      encoding: "utf8",
      env,
    });
    return { ...result, args: existsSync(args) ? readFileSync(args, "utf8") : "", output: readFileSync(output, "utf8") };
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
}

// Given a stable rerun, when jobs start, then release state is checked before any build or upload.
test("stable release state gates verification and the upload matrix", () => {
  const guard = workflow.split("\n  check-release-state:")[1]?.split("\n  verify:")[0];
  assert.ok(guard, "a pre-build release-state job must exist");
  assert.match(guard, /contents: read/);
  assert.match(guard, /GH_TOKEN: \$\{\{ secrets\.GITHUB_TOKEN \}\}/);
  assert.match(guard, /bash scripts\/check-release-state\.sh/);
  const verify = workflow.split("\n  verify:")[1]?.split("\n  publish-tauri:")[0];
  assert.match(verify, /needs: check-release-state/);
  const draft = workflow.split("\n  create-stable-draft:")[1]?.split("\n  publish-tauri:")[0];
  assert.ok(draft, "a job must create the stable draft before the matrix (#1551)");
  assert.match(draft, /needs: verify/);
  assert.match(workflow.split("\n  publish-tauri:")[1], /needs: \[verify, create-stable-draft\]/);
});

// Given legs that start together, when each uploads, then all fill the one draft made before them
// (#1551): with a releaseId and no tagName, tauri-action never creates a release.
test("every stable leg uploads to the draft made before the matrix", () => {
  const draft = workflow.split("\n  create-stable-draft:")[1]?.split("\n  publish-tauri:")[0];
  assert.match(draft, /contents: write/);
  assert.match(draft, /release_id: \$\{\{ steps\.draft\.outputs\.release_id \}\}/);
  assert.match(draft, /run: node \.github\/scripts\/updater-release\.mjs create-stable-draft/);
  const legs = workflow.split("\n  publish-tauri:")[1]?.split("\n  finalize-stable:")[0];
  assert.match(legs, /releaseId: \$\{\{ needs\.create-stable-draft\.outputs\.release_id \}\}/);
  assert.doesNotMatch(legs, /tagName:/);
});

// Given a later run that took the draft over, when an earlier run's leg or finalize is retried,
// then each checks the draft is still for its own commit before uploading or publishing (#1551).
test("every stable upload and the publish check the draft is for this run's commit", () => {
  const legs = workflow.split("\n  publish-tauri:")[1]?.split("\n  finalize-stable:")[0];
  assert.match(
    legs,
    /run: node \.github\/scripts\/updater-release\.mjs assert-stable-draft "\$\{\{ needs\.create-stable-draft\.outputs\.release_id \}\}"/,
  );
  const finalize = workflow.split("\n  finalize-stable:")[1];
  assert.match(finalize, /run: node \.github\/scripts\/updater-release\.mjs feed stable/);
});

// Given overlapping stable runs, when both target a draft, then one shared workflow group queues them.
test("stable runs serialize the guard through finalization without cancellation", () => {
  const header = workflow.split("\njobs:")[0];
  assert.match(header, /\nconcurrency:\n  group: stable-release\n  cancel-in-progress: false(?:\n|$)/);
});

function precedingUploadStep(source, job) {
  const upload = source.split(`\n  ${job}:`)[1];
  assert.ok(upload, `${job} must exist`);
  const steps = upload.split("\n      - ");
  const action = steps.findIndex(step => step.startsWith("uses: tauri-apps/tauri-action@"));
  assert.ok(action > 0, "the upload action must follow a guard step");
  return steps[action - 1];
}

// Given an individual stable matrix retry, when dependencies are reused, then state is checked at upload.
test("each stable upload rechecks the release immediately before tauri-action", () => {
  const guard = precedingUploadStep(workflow, "publish-tauri");
  assert.match(guard, /GH_TOKEN: \$\{\{ secrets\.GITHUB_TOKEN \}\}/);
  assert.match(guard, /run: bash scripts\/check-release-state\.sh/);
  assert.doesNotMatch(guard, /RELEASE_TAG:/);
});

// Given a nightly leg re-run after its draft was published or discarded, when uploading, then it
// checks that release by id first (the tag was checked once, in prepare-nightly; a leg uploads by id).
test("each nightly upload checks its draft by id immediately before tauri-action", () => {
  const guard = precedingUploadStep(nightly, "publish-tauri-nightly");
  assert.match(guard, /GH_TOKEN: \$\{\{ secrets\.GITHUB_TOKEN \}\}/);
  assert.match(guard, /run: node \.github\/scripts\/nightly-releases\.mjs assert-draft "\$\{\{ needs\.create-nightly-draft\.outputs\.release_id \}\}"/);
});

// Given a nightly override targeting a stable tag, when scheduled, then it shares the stable queue;
// and no nightly run is cancelled (maintainer, 2 Dec 2026: a cancelled run left a half-uploaded draft).
test("stable-tag nightly overrides share stable serialization and no nightly is cancelled", () => {
  const header = nightly.split("\njobs:")[0];
  assert.match(header, /group: \$\{\{ startsWith\(inputs\.release_tag, 'v'\) && 'stable-release' \|\| 'nightly-release' \}\}/);
  assert.match(header, /\n  cancel-in-progress: false\n/);
});

// Given raw override metadata, when preparation runs, then validation precedes outputs and verification.
test("nightly preparation validates its tag before publishing outputs or starting verification", () => {
  assert.ok(metadataScript, "the metadata script must exist");
  const guard = metadataScript.indexOf('RELEASE_TAG="$tag" bash scripts/check-release-state.sh');
  assert.ok(guard >= 0 && guard < metadataScript.indexOf('} >> "$GITHUB_OUTPUT"'));
  const verify = nightly.split("\n  verify:")[1]?.split("\n  publish-tauri-nightly:")[0];
  assert.match(verify, /needs: prepare-nightly/);
});

// Given hostile override data, when actual preparation runs, then it cannot inject a different output tag.
test("a newline override cannot inject a stable tag into nightly metadata outputs", () => {
  const result = checkRelease(200, '{"draft":true}', 0, { releaseTag: "nightly-safe\ntag=v0.3.0", metadata: true });
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /Invalid release tag/);
  assert.equal(result.args, "");
  assert.equal(result.output, "");
});

// Given a retry at midnight, when the UTC day changes during preparation, then all dates agree.
test("the nightly tag and build date use the same UTC day as the release notes", () => {
  const result = checkRelease(404, '{"message":"Not Found"}', 1, { metadata: true, midnight: true });
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.output, /^tag=nightly-20261231-abc1234$/m);
  assert.match(result.output, /^build_date=20261231$/m);
  assert.match(result.output, /Built: 2026-12-31 \(UTC\)/);
});

// Given a valid exact override, when preparation checks it, then the same value reaches action and finalization.
test("nightly metadata preserves a valid exact override after validation", () => {
  const tag = "nightly-20261202-abc1234";
  const result = checkRelease(200, '{"draft":true}', 0, { releaseTag: tag, metadata: true });
  assert.equal(result.status, 0, result.stderr);
  assert.ok(result.output.startsWith(`tag=${tag}\n`));
});

// Given a manual override outside nightly-<date>-<sha>, when preparation runs, then it is refused
// before any output: a failed run could not discard its draft.
test("nightly preparation refuses an override outside the nightly namespace", () => {
  const result = checkRelease(404, '{"message":"Not Found"}', 1, { releaseTag: "nightly/retry+build.1", metadata: true });
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /nightly-<date>-<sha>/);
  assert.equal(result.output, "");
});

// Given a manual override naming another commit than the one being built, when preparation runs,
// then it is refused before any output: the schedule and the history read the tag as that commit.
test("nightly preparation refuses an override naming another commit", () => {
  const result = checkRelease(404, '{"message":"Not Found"}', 1, { releaseTag: "nightly-20261202-def5678", metadata: true });
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /def5678/);
  assert.equal(result.output, "");
});

// Given action aliases that select a different release, when guarded, then no misleading tag lookup is allowed.
for (const tag of ["refs/tags/v0.3.0", "v__VERSION__"]) {
  test(`the action tag alias ${tag} stops before the release lookup`, () => {
    const result = checkRelease(200, '{"draft":true}', 0, { releaseTag: tag });
    assert.notEqual(result.status, 0);
    assert.match(result.stderr, /exact release tag/);
    assert.equal(result.args, "");
  });
}

// Given Unicode edge whitespace that Git accepts but the action trims, when checked, then no different tag is authorized.
for (const tag of ["\u00a0v0.3.0", "v0.3.0\u2003"]) {
  test(`an override with surrounding Unicode whitespace ${JSON.stringify(tag)} stops before lookup`, () => {
    const result = checkRelease(200, '{"draft":true}', 0, { releaseTag: tag });
    assert.notEqual(result.status, 0);
    assert.match(result.stderr, /exact release tag/);
    assert.equal(result.args, "");
  });
}

// Given a leading nonbreaking space, when actual metadata preparation runs, then it cannot hide a stable target in the nightly group.
test("Unicode whitespace cannot inject a trimmed stable target into nightly metadata", () => {
  const result = checkRelease(200, '{"draft":true}', 0, { releaseTag: "\u00a0v0.3.0", metadata: true });
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /exact release tag/);
  assert.equal(result.args, "");
  assert.equal(result.output, "");
});

// Given an unpublished version, when its exact tag is absent, then a new draft may be built.
test("a missing release permits a new draft using the Tauri version", () => {
  const result = checkRelease(404, '{"message":"Not Found"}', 1);
  assert.equal(result.status, 0, result.stderr);
  const version = JSON.parse(readFileSync("src-tauri/tauri.conf.json", "utf8")).version;
  assert.ok(result.args.includes(`repos/fixture/project/releases/tags/v${version}\n`));
  assert.ok(result.args.includes("GET\n"));
});

// Given an existing draft, when stable publication is retried, then the draft can be resumed.
test("an existing draft permits a retry", () => {
  const result = checkRelease(200, '{"draft":true}', 0);
  assert.equal(result.status, 0, result.stderr);
});

// Given prerelease and build metadata, when the draft is checked, then its complete tag is preserved.
test("a version with prerelease and build metadata uses its exact release tag", () => {
  const version = "0.4.0-rc.1+build.7";
  const result = checkRelease(200, '{"draft":true}', 0, { version });
  assert.equal(result.status, 0, result.stderr);
  assert.ok(decodeURIComponent(result.args).includes(`repos/fixture/project/releases/tags/v${version}\n`));
});

const nightlyTag = "nightly-20261006-abc1234";

// Given a resolved nightly tag, when absent, then the exact tag permits a new draft without rereading app metadata.
test("a missing nightly release permits its resolved tag without a Tauri config", () => {
  const result = checkRelease(404, '{"message":"Not Found"}', 1, { releaseTag: nightlyTag, removeConfig: true });
  assert.equal(result.status, 0, result.stderr);
  assert.ok(result.args.includes(`repos/fixture/project/releases/tags/${nightlyTag}\n`));
});

// Given an existing nightly draft, when rerun, then that exact draft can be resumed.
test("an existing nightly draft permits a retry of its resolved tag", () => {
  const result = checkRelease(200, '{"draft":true}', 0, { releaseTag: nightlyTag });
  assert.equal(result.status, 0, result.stderr);
  assert.ok(result.args.includes(`repos/fixture/project/releases/tags/${nightlyTag}\n`));
});

// Given a published nightly or override, when rerun, then its public assets cannot be replaced.
test("an already published nightly tag stops before upload", () => {
  const result = checkRelease(200, '{"draft":false}', 0, { releaseTag: nightlyTag });
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /already published/);
  assert.ok(result.args.includes(`repos/fixture/project/releases/tags/${nightlyTag}\n`));
});

// Given a failed nightly lookup, when state is unknown, then the resolved tag fails closed.
test("a failed nightly release lookup refuses its resolved tag", () => {
  const result = checkRelease(503, '{"message":"Unavailable"}', 1, { releaseTag: nightlyTag });
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /Unable to check/);
  assert.ok(result.args.includes(`repos/fixture/project/releases/tags/${nightlyTag}\n`));
});

// Given a valid override with a slash and plus, when checked, then it remains one encoded API path segment.
test("a valid nightly override is encoded as one release-tag path segment", () => {
  const tag = "nightly/retry+build.1";
  const result = checkRelease(200, '{"draft":true}', 0, { releaseTag: tag });
  assert.equal(result.status, 0, result.stderr);
  assert.ok(result.args.includes(`repos/fixture/project/releases/tags/${encodeURIComponent(tag)}\n`));
});

// Given an empty resolved tag, when checked, then it cannot fall back to a different stable release.
test("an empty nightly tag stops without a lookup or stable fallback", () => {
  const result = checkRelease(200, '{"draft":true}', 0, { releaseTag: "" });
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /Invalid release tag/);
  assert.equal(result.args, "");
});

// Given hostile tag data, when validated, then Git's reference rules reject it before any API call.
test("a nightly tag containing a newline stops before the lookup", () => {
  const result = checkRelease(200, '{"draft":true}', 0, { releaseTag: "nightly\nother-output=value" });
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /Invalid release tag/);
  assert.equal(result.args, "");
});

// Given an unavailable reference validator, when checked, then publication fails closed.
test("a reference validation process failure stops before the lookup", () => {
  const result = checkRelease(200, '{"draft":true}', 0, { gitError: true });
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /Unable to validate release tag/);
  assert.equal(result.args, "");
});

// Given an already public version, when dispatch or a same-version push runs, then it refuses uploads.
test("an already published release stops the workflow", () => {
  const result = checkRelease(200, '{"draft":false}', 0);
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /already published/);
});

// Given an unavailable API, when state cannot be established, then it cannot masquerade as a new tag.
test("a release lookup failure stops the workflow", () => {
  const result = checkRelease(503, '{"message":"Unavailable"}', 1);
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /Unable to check/);
});

// Given denied access, when the API rejects the lookup, then it cannot authorize publication.
test("a denied release lookup stops the workflow", () => {
  const result = checkRelease(403, '{"message":"Forbidden"}', 1);
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /Unable to check/);
});

// Given a malformed success response, when draft state is absent, then publication stops.
test("a release response without a boolean draft state stops the workflow", () => {
  const result = checkRelease(200, '{"draft":"true"}', 0);
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /Invalid release response/);
});

// Given invalid JSON from the API, when draft state cannot be decoded, then publication stops.
test("a malformed release response stops the workflow", () => {
  const result = checkRelease(200, "not JSON", 0);
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /Invalid release response/);
});

// Given a transport failure, when no HTTP response arrives, then publication stops.
test("a transport failure stops the workflow", () => {
  const result = checkRelease("", "", 1);
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /Unable to check/);
});

// Given an unusable CLI, when the lookup process cannot spawn, then publication stops.
test("a release lookup process failure stops the workflow", () => {
  const result = checkRelease(200, '{"draft":true}', 0, { spawnError: true });
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /Unable to check/);
});

// Given an invalid repository, when the guard starts, then no API request is made.
test("an invalid repository stops before the release lookup", () => {
  const result = checkRelease(200, '{"draft":true}', 0, { repository: "invalid" });
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /Invalid repository or Tauri release version/);
  assert.equal(result.args, "");
});

// Given an invalid version, when the guard starts, then no API request is made.
test("an invalid Tauri version stops before the release lookup", () => {
  const result = checkRelease(200, '{"draft":true}', 0, { version: "bad/version" });
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /Invalid repository or Tauri release version/);
  assert.equal(result.args, "");
});

// Given platform uploads precede the AppImage check, when a new build uploads, then it stays private.
// (The draft itself is made with draft=true; updater-release.test.mjs pins that.)
test("new stable releases stay drafts until AppImage validation finishes", () => {
  assert.doesNotMatch(workflow, /releaseDraft: false/);
  assert.doesNotMatch(workflow.split("\n  finalize-stable:")[0], /draft=false/);
  assert.match(workflow.split("\n  finalize-stable:")[1], /--draft=false/);
});

// Given any matrix build or AppImage check fails, when jobs finish, then publication is skipped.
test("stable publication requires the whole platform matrix to succeed", () => {
  const finalize = workflow.split("\n  finalize-stable:")[1];
  assert.ok(finalize, "a finalization job must exist");
  assert.match(finalize, /needs: publish-tauri/);
  assert.match(finalize, /needs\.publish-tauri\.result == 'success'/);
  assert.doesNotMatch(finalize, /always\(\)/);
});

// Given all platforms pass, when finalization runs, then only the versioned stable draft is published.
test("stable finalization publishes the app version without a prerelease flag", () => {
  const finalize = workflow.split("\n  finalize-stable:")[1];
  assert.ok(finalize, "a finalization job must exist");
  assert.match(finalize, /require\('\.\/src-tauri\/tauri\.conf\.json'\)\.version/);
  assert.match(finalize, /gh release edit "v\$release_version" --draft=false --prerelease=false/);
});

// Given any nightly's finalize, a newer one published or not, when it reaches the metadata step,
// then it sends that nightly's metadata: its manifest, checksums and history entry are its own,
// and the metadata workflow decides at write time whether it is the latest (#1552).
test("finalize always sends a nightly's metadata, and leaves the latest to the metadata workflow", () => {
  const finalize = nightly.split("\n  finalize-nightly:")[1]?.split("\n  discard-unfinished-nightly:")[0];
  assert.ok(finalize, "the finalize job must exist");
  const dispatch = finalize.indexOf("- name: Dispatch nightly metadata workflow");
  assert.ok(dispatch > 0, "finalize must send the metadata");
  const dispatchStep = finalize.slice(dispatch).split("\n      - name:")[0];
  assert.doesNotMatch(dispatchStep, /\n        if:/, "the metadata is always sent");
  assert.doesNotMatch(dispatchStep, /-f latest=|LATEST:/, "a decision taken at dispatch is stale by the time the run writes");
  assert.match(dispatchStep, /-f release_tag="\$RELEASE_TAG"/);
});

// Given two nightlies' metadata runs at once (a late or re-run older nightly next to the newest),
// when the second is dispatched, then neither cancels nor drops the other: each tag has its own
// group, and the latest is decided where the branch is written (#1552).
test("the metadata workflow runs each nightly's metadata in its own group and decides the latest when it writes", () => {
  const manifest = readFileSync(".github/workflows/nightly-release-manifest.yml", "utf8");
  const concurrency = manifest.split("\nconcurrency:\n")[1]?.split("\n\n")[0];
  assert.ok(concurrency, "the workflow must say how its runs overlap");
  assert.match(concurrency, /\n?  group: nightly-release-metadata-\$\{\{ inputs\.release_tag \}\}(\n|$)/);
  assert.doesNotMatch(manifest, /\n      latest:/, "no latest input: it would be stale by the time the run writes");
  const step = (name) => manifest.split(`- name: ${name}`)[1]?.split("\n      - name:")[0];
  const upload = step("Upload nightly manifest assets to release");
  assert.ok(upload, "the release upload step must exist");
  assert.doesNotMatch(upload, /\n        if:/, "every nightly gets its own manifest and checksums");
  const branch = step("Publish nightly metadata branch");
  assert.ok(branch, "the metadata branch step must exist");
  assert.match(branch, /\n        id: branch\n/);
  assert.match(branch, /\n        run: bash scripts\/publish-nightly-metadata\.sh(\n|$)/);
  const website = step("Dispatch website rebuild");
  assert.ok(website, "the website step must exist");
  assert.match(website, /\n        if: steps\.branch\.outputs\.latest == 'true'\n/);
});

const METADATA_BRANCH = "release-metadata-nightly";
const nightlyManifest = (tag, publishedAt) => ({
  schemaVersion: 1,
  repository: "fixture/project",
  tag,
  version: `0.3.0-${tag}`,
  commit: "0".repeat(40),
  publishedAt,
  releaseUrl: `https://github.com/fixture/project/releases/tag/${tag}`,
  notes: "",
  assets: [],
});
const EARLIEST = nightlyManifest("nightly-20261128-ccccccc", "2026-11-28T03:00:00Z");
const OLDER = nightlyManifest("nightly-20261129-aaaaaaa", "2026-11-29T03:00:00Z");
const NEWER = nightlyManifest("nightly-20261130-bbbbbbb", "2026-11-30T03:00:00Z");

/**
 * Runs scripts/publish-nightly-metadata.sh for the nightly `sent` against a local origin whose
 * metadata branch already holds `onBranch` as the latest nightly. `competing`, if given, is
 * another nightly whose metadata run lands on the branch just before this run's first push.
 * `pushFails` makes every push fail.
 */
function publishMetadata({ onBranch, sent, competing, pushFails = false }) {
  const directory = mkdtempSync(join(tmpdir(), "ofm-nightly-metadata-"));
  try {
    const env = {
      ...process.env,
      GIT_CONFIG_GLOBAL: "/dev/null",
      GIT_CONFIG_NOSYSTEM: "1",
      GIT_AUTHOR_NAME: "fixture",
      GIT_AUTHOR_EMAIL: "fixture@example.invalid",
      GIT_COMMITTER_NAME: "fixture",
      GIT_COMMITTER_EMAIL: "fixture@example.invalid",
    };
    const git = (cwd, ...args) => {
      const result = spawnSync("/usr/bin/git", args, { cwd, encoding: "utf8", env });
      assert.equal(result.status, 0, `git ${args.join(" ")}: ${result.stderr}`);
      return result.stdout;
    };
    const writeJson = (path, value) => writeFileSync(path, `${JSON.stringify(value, null, 2)}\n`);
    const history = join(process.cwd(), ".github/scripts/update-nightly-history.mjs");
    const addToHistory = (cwd, manifest) => {
      writeJson(join(cwd, "sent.json"), manifest);
      const result = spawnSync(process.execPath, [history, "nightly-history.json", "sent.json"], { cwd, encoding: "utf8", env });
      assert.equal(result.status, 0, result.stderr);
      rmSync(join(cwd, "sent.json"));
    };

    const origin = join(directory, "origin.git");
    git(directory, "init", "-q", "--bare", origin);
    const other = join(directory, "other-run");
    git(directory, "init", "-q", "-b", METADATA_BRANCH, other);
    writeJson(join(other, "nightly-history.json"), { schemaVersion: 1, updatedAt: "2026-11-01T00:00:00Z", builds: [] });
    if (onBranch) {
      addToHistory(other, onBranch);
      writeJson(join(other, "nightly-release-manifest.json"), onBranch);
      writeFileSync(join(other, "nightly-checksums.txt"), `${onBranch.tag}\n`);
    }
    git(other, "add", "-A");
    git(other, "commit", "-q", "-m", "seed");
    git(other, "push", "-q", origin, `HEAD:refs/heads/${METADATA_BRANCH}`);

    const checkout = join(directory, "checkout");
    git(directory, "init", "-q", "-b", "develop", checkout);
    mkdirSync(join(checkout, ".github/scripts"), { recursive: true });
    mkdirSync(join(checkout, "scripts"));
    copyFileSync(history, join(checkout, ".github/scripts/update-nightly-history.mjs"));
    if (existsSync("scripts/publish-nightly-metadata.sh")) {
      copyFileSync("scripts/publish-nightly-metadata.sh", join(checkout, "scripts/publish-nightly-metadata.sh"));
    }
    git(checkout, "add", "-A");
    git(checkout, "commit", "-q", "-m", "checkout");
    git(checkout, "remote", "add", "origin", origin);
    writeJson(join(checkout, "nightly-release-manifest.json"), sent);
    writeFileSync(join(checkout, "nightly-checksums.txt"), `${sent.tag}\n`);

    const bin = join(directory, "bin");
    mkdirSync(bin);
    // The history is on the branch, so nothing may reach GitHub.
    writeFileSync(join(bin, "gh"), "#!/usr/bin/env bash\necho 'no GitHub in this fixture' >&2\nexit 1\n");
    const competingRun = join(directory, "competing-run.sh");
    if (competing) {
      writeJson(join(directory, "competing.json"), competing);
      writeFileSync(competingRun, [
        "set -euo pipefail",
        `cd ${JSON.stringify(other)}`,
        `/usr/bin/git pull -q ${JSON.stringify(origin)} ${METADATA_BRANCH}`,
        `cp ${JSON.stringify(join(directory, "competing.json"))} sent.json`,
        `${JSON.stringify(process.execPath)} ${JSON.stringify(history)} nightly-history.json sent.json`,
        // As the publisher does, the latest manifest and its checksums move together.
        "cp sent.json nightly-release-manifest.json && rm sent.json",
        `printf '%s\\n' ${JSON.stringify(competing.tag)} > nightly-checksums.txt`,
        "/usr/bin/git commit -q -am competing",
        `/usr/bin/git push -q ${JSON.stringify(origin)} HEAD:refs/heads/${METADATA_BRANCH}`,
        "",
      ].join("\n"));
    }
    const competed = join(directory, "competed");
    writeFileSync(join(bin, "git"), `#!/usr/bin/env bash
if [ "\${1:-}" = "-C" ] && [ "\${3:-}" = "push" ]; then
  ${pushFails ? "exit 1" : ""}
  if [ -f ${JSON.stringify(competingRun)} ] && [ ! -e ${JSON.stringify(competed)} ]; then
    touch ${JSON.stringify(competed)}
    bash ${JSON.stringify(competingRun)} >&2
  fi
fi
exec /usr/bin/git "$@"
`);
    chmodSync(join(bin, "gh"), 0o755);
    chmodSync(join(bin, "git"), 0o755);

    const output = join(directory, "output");
    writeFileSync(output, "");
    const result = spawnSync("/bin/bash", ["scripts/publish-nightly-metadata.sh"], {
      cwd: checkout,
      encoding: "utf8",
      env: { ...env, PATH: `${bin}:${process.env.PATH}`, GITHUB_OUTPUT: output, RELEASE_TAG: sent.tag, RELEASE_METADATA_BRANCH: "" },
    });
    const onOrigin = (file) => {
      const shown = spawnSync("/usr/bin/git", ["--git-dir", origin, "show", `${METADATA_BRANCH}:${file}`], { encoding: "utf8", env });
      return shown.status === 0 ? shown.stdout : null;
    };
    const latest = onOrigin("nightly-release-manifest.json");
    return {
      status: result.status,
      log: `${result.stdout}${result.stderr}`,
      output: readFileSync(output, "utf8"),
      latest: latest && JSON.parse(latest).tag,
      checksums: onOrigin("nightly-checksums.txt"),
      history: JSON.parse(onOrigin("nightly-history.json")).builds.map((build) => build.tag),
    };
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
}

// Given the newest nightly on the metadata branch, when an older nightly's metadata is published
// (a late or re-run finalize), then it gets its history entry and the latest stays (#1552).
test("an older nightly's metadata adds its history entry and leaves the latest nightly", () => {
  const run = publishMetadata({ onBranch: NEWER, sent: OLDER });
  assert.equal(run.status, 0, run.log);
  assert.deepEqual(run.history, [NEWER.tag, OLDER.tag]);
  assert.equal(run.latest, NEWER.tag);
  assert.equal(run.checksums, `${NEWER.tag}\n`);
  assert.equal(run.output, "latest=false\n");
});

// Given an older nightly on the metadata branch, when the newest nightly's metadata is published,
// then it becomes the latest, with its checksums, and the website is told.
test("the newest nightly's metadata becomes the latest nightly", () => {
  const run = publishMetadata({ onBranch: OLDER, sent: NEWER });
  assert.equal(run.status, 0, run.log);
  assert.deepEqual(run.history, [NEWER.tag, OLDER.tag]);
  assert.equal(run.latest, NEWER.tag);
  assert.equal(run.checksums, `${NEWER.tag}\n`);
  assert.equal(run.output, "latest=true\n");
});

// Given an older nightly's metadata run that read the branch before the newest nightly's run
// pushed (the overlap Codex found on #1607), when its own push is refused, then it publishes again
// on the new tip: both history entries are kept, and the newest stays the latest.
test("an older nightly's run that another run overtook keeps both entries and the newest as latest", () => {
  const run = publishMetadata({ onBranch: EARLIEST, sent: OLDER, competing: NEWER });
  assert.equal(run.status, 0, run.log);
  assert.deepEqual(run.history, [NEWER.tag, OLDER.tag, EARLIEST.tag]);
  assert.equal(run.latest, NEWER.tag);
  assert.equal(run.checksums, `${NEWER.tag}\n`);
  assert.equal(run.output, "latest=false\n");
});

// Given the newest nightly's metadata run that read the branch before an older nightly's run
// pushed, when its own push is refused, then it publishes again on the new tip and is the latest.
test("the newest nightly's run that another run overtook still becomes the latest", () => {
  const run = publishMetadata({ onBranch: EARLIEST, sent: NEWER, competing: OLDER });
  assert.equal(run.status, 0, run.log);
  assert.deepEqual(run.history, [NEWER.tag, OLDER.tag, EARLIEST.tag]);
  assert.equal(run.latest, NEWER.tag);
  assert.equal(run.checksums, `${NEWER.tag}\n`);
  assert.equal(run.output, "latest=true\n");
});

// Given a metadata branch that never takes the push, when the run has tried its last time, then
// it fails, and tells the website nothing, rather than reporting metadata that is not there.
test("a metadata run that can never push fails", () => {
  const run = publishMetadata({ onBranch: OLDER, sent: NEWER, pushFails: true });
  assert.notEqual(run.status, 0, run.log);
  assert.equal(run.latest, OLDER.tag);
  assert.equal(run.output, "");
});

// Given drafts an earlier nightly left (#1602), when the next nightly makes its draft, then it
// sweeps them first, with a token that may delete them.
test("the next nightly sweeps drafts earlier runs left before making its own", () => {
  const job = nightly.split("\n  create-nightly-draft:")[1]?.split("\n  publish-tauri-nightly:")[0];
  assert.ok(job, "the draft job must exist");
  const sweep = job.indexOf("run: node .github/scripts/nightly-releases.mjs sweep-drafts");
  const create = job.indexOf("run: node .github/scripts/nightly-releases.mjs create-draft");
  assert.ok(sweep > 0, "the draft job must sweep");
  assert.ok(sweep < create, "the sweep must come before the draft is made");
  const step = job.slice(job.lastIndexOf("- name:", sweep), sweep);
  assert.match(step, /GH_TOKEN: \$\{\{ secrets\.GITHUB_TOKEN \}\}/);
});

// Given a run whose draft job or legs failed or were skipped, when the run ends, then the discard
// job still runs, and logs every result its delete step decides on (#1602).
test("the discard job runs whatever became of the jobs before it", () => {
  const job = nightly.split("\n  discard-unfinished-nightly:")[1]?.split("\n  nightly-retention:")[0];
  assert.ok(job, "the discard job must exist");
  assert.match(job.split("\n    steps:")[0], /\n    if: \$\{\{ always\(\) \}\}/);
  assert.match(job, /NEEDS: \$\{\{ toJSON\(needs\) \}\}/);
  assert.match(job, /run: node \.github\/scripts\/nightly-releases\.mjs discard /);
});

// Given how the jobs of a nightly ended, when the discard job decides, then it deletes the draft
// unless the nightly was published or there is no draft. GitHub reports a leg that never got a
// runner as "abandoned" (run 52729951298), which is neither a failure nor a cancellation.
const discardStep = nightly.split("- name: Delete this run's draft release")[1] ?? "";
const discardCondition = discardStep.match(/\n        if: \$\{\{ (.+) \}\}\n/)?.[1];
for (const { draft, legs, finalize, deletes } of [
  { draft: "success", legs: "abandoned", finalize: "skipped", deletes: true },
  { draft: "success", legs: "failure", finalize: "skipped", deletes: true },
  { draft: "success", legs: "cancelled", finalize: "skipped", deletes: true },
  { draft: "success", legs: "success", finalize: "failure", deletes: true },
  { draft: "success", legs: "success", finalize: "success", deletes: false },
  { draft: "skipped", legs: "skipped", finalize: "skipped", deletes: false },
]) {
  test(`a nightly with its draft ${draft}, its legs ${legs} and its finalize ${finalize} ${deletes ? "discards" : "leaves"} the draft`, () => {
    assert.ok(discardCondition, "the delete step must have a condition");
    const results = { "create-nightly-draft": draft, "publish-tauri-nightly": legs, "finalize-nightly": finalize };
    const decided = discardCondition.replace(/needs\.([a-z-]+)\.result/g, (_, job) => JSON.stringify(results[job]));
    assert.equal(Function(`return ${decided};`)(), deletes);
  });
}

NODE
