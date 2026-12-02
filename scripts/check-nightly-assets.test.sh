#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
node --input-type=module <<'NODE'
import assert from "node:assert/strict";
import { chmodSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
import test from "node:test";

// The assets of nightly-20261201-e128a84, a nightly every platform finished.
const complete = [
  "Openfoot.Manager.Nightly-0.3.0-1.aarch64.rpm",
  "Openfoot.Manager.Nightly-0.3.0-1.x86_64.rpm",
  "Openfoot.Manager.Nightly_0.3.0_aarch64.app.tar.gz",
  "Openfoot.Manager.Nightly_0.3.0_aarch64.AppImage",
  "Openfoot.Manager.Nightly_0.3.0_aarch64.dmg",
  "Openfoot.Manager.Nightly_0.3.0_amd64.AppImage",
  "Openfoot.Manager.Nightly_0.3.0_amd64.deb",
  "Openfoot.Manager.Nightly_0.3.0_arm64.deb",
  "Openfoot.Manager.Nightly_0.3.0_x64-setup.exe",
  "Openfoot.Manager.Nightly_0.3.0_x64.app.tar.gz",
  "Openfoot.Manager.Nightly_0.3.0_x64.dmg",
  "Openfoot.Manager.Nightly_0.3.0_x64_en-US.msi",
];
const windows = complete.filter((name) => name.endsWith(".exe") || name.endsWith(".msi"));

// Runs scripts/check-nightly-assets.sh against a fake `gh` that lists the given asset names.
function check({ tag = "nightly-20261201-e128a84", assets = complete, viewExit = 0 }) {
  const directory = mkdtempSync(join(tmpdir(), "ofm-nightly-assets-"));
  try {
    symlinkSync("/bin/bash", join(directory, "bash"));
    writeFileSync(join(directory, "gh"), `#!/bin/bash
[[ "$1 $2 $3" == "release view $RELEASE_TAG" ]] || { echo "unexpected: $*" >&2; exit 9; }
[[ "$FIXTURE_VIEW_EXIT" == 0 ]] || exit "$FIXTURE_VIEW_EXIT"
printf '%s' "$FIXTURE_ASSETS"
`);
    chmodSync(join(directory, "gh"), 0o755);
    return spawnSync("/bin/bash", ["scripts/check-nightly-assets.sh"], {
      encoding: "utf8",
      env: {
        PATH: `${directory}:/usr/bin:/bin`,
        RELEASE_TAG: tag,
        FIXTURE_ASSETS: assets.map((name) => `${name}\n`).join(""),
        FIXTURE_VIEW_EXIT: String(viewExit),
      },
    });
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
}

// Given a draft holding every platform's installers, when finalize checks it, then it may publish.
test("a nightly with every platform may be published", () => {
  const result = check({});
  assert.equal(result.status, 0, result.stderr);
});

// Given a draft whose Windows leg failed, when finalize checks it, then it refuses and names Windows.
test("a nightly without Windows is not published", () => {
  const result = check({ assets: complete.filter((name) => !windows.includes(name)) });
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /Windows/);
});

// Given a draft re-created by re-running only the failed Windows leg, when finalize checks it,
// then it refuses: macOS and Linux are missing.
test("a Windows-only re-run is not published", () => {
  const result = check({ assets: windows });
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /macOS/);
  assert.match(result.stderr, /Linux/);
});

// Given one Intel macOS build missing, when finalize checks it, then it refuses: each matrix leg counts.
test("a nightly missing one macOS architecture is not published", () => {
  const result = check({ assets: complete.filter((name) => !name.includes("_x64.dmg") && !name.includes("_x64.app")) });
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /macOS x64/);
});

// Given the release cannot be read, when finalize checks it, then it refuses rather than publish blind.
test("an unreadable release is not published", () => {
  const result = check({ viewExit: 1 });
  assert.notEqual(result.status, 0);
});
NODE
