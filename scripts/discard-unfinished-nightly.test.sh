#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
node --input-type=module <<'NODE'
import assert from "node:assert/strict";
import { chmodSync, existsSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
import test from "node:test";

// Runs scripts/discard-unfinished-nightly.sh against a fake `gh` that answers `release view` as
// told and records every call, so no test can reach GitHub.
function discard({ tag, viewExit = 0, isDraft = "true" }) {
  const directory = mkdtempSync(join(tmpdir(), "ofm-discard-nightly-"));
  try {
    symlinkSync("/bin/bash", join(directory, "bash"));
    const calls = join(directory, "calls");
    writeFileSync(calls, "");
    writeFileSync(join(directory, "gh"), `#!/bin/bash
printf '%s\\n' "$*" >> "$FIXTURE_CALLS"
if [[ "$1 $2" == "release view" ]]; then
  [[ "$FIXTURE_VIEW_EXIT" == 0 ]] || exit "$FIXTURE_VIEW_EXIT"
  printf '%s\\n' "$FIXTURE_IS_DRAFT"
fi
exit 0
`);
    chmodSync(join(directory, "gh"), 0o755);
    const env = {
      PATH: `${directory}:/usr/bin:/bin`,
      FIXTURE_CALLS: calls,
      FIXTURE_VIEW_EXIT: String(viewExit),
      FIXTURE_IS_DRAFT: isDraft,
    };
    if (tag !== undefined) env.RELEASE_TAG = tag;
    const result = spawnSync("/bin/bash", ["scripts/discard-unfinished-nightly.sh"], { encoding: "utf8", env });
    const recorded = existsSync(calls) ? readFileSync(calls, "utf8").trim().split("\n").filter(Boolean) : [];
    return { ...result, calls: recorded };
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
}

const deletes = (calls) => calls.filter((call) => call.startsWith("release delete"));

// Given a run that did not finish and left its draft (a draft has no git tag yet), when the cleanup runs, then the draft goes.
test("an unfinished nightly's draft is deleted", () => {
  const result = discard({ tag: "nightly-20261201-dfb5cc8" });
  assert.equal(result.status, 0, result.stderr);
  assert.deepEqual(deletes(result.calls), ["release delete nightly-20261201-dfb5cc8 --yes"]);
});

// Given a release that is already published, when the cleanup runs, then it is never touched.
test("a published nightly is never deleted", () => {
  const result = discard({ tag: "nightly-20261201-d5b8665", isDraft: "false" });
  assert.equal(result.status, 0, result.stderr);
  assert.deepEqual(deletes(result.calls), []);
});

// Given no release for the tag (every platform failed before creating it), when the cleanup runs, then there is nothing to do.
test("no release means nothing to delete", () => {
  const result = discard({ tag: "nightly-20261201-0899164", viewExit: 1 });
  assert.equal(result.status, 0, result.stderr);
  assert.deepEqual(deletes(result.calls), []);
});

// Given a stable-tag override run through the nightly workflow, when it fails, then its draft stays for a person to look at.
test("a stable tag is never deleted by the nightly cleanup", () => {
  const result = discard({ tag: "v0.4.0" });
  assert.equal(result.status, 0, result.stderr);
  assert.deepEqual(result.calls, []);
});

// Given no tag at all, when the cleanup runs, then it refuses rather than guess.
test("no tag is a failure, not a guess", () => {
  const result = discard({});
  assert.notEqual(result.status, 0);
  assert.deepEqual(result.calls, []);
});
NODE
