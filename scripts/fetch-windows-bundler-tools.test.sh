#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
node --input-type=module <<'NODE'
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
import test from "node:test";

const script = readFileSync("scripts/fetch-windows-bundler-tools.sh", "utf8");

// Given the bundler's URLs and hashes copied into the script for one Tauri CLI version, when the
// CLI in package-lock.json changes, then this fails until someone re-reads tauri-bundler's
// nsis/mod.rs and msi/mod.rs at the new tag and updates them (a stale hash only costs a fallback
// to the bundler's own download, but a silent one would never be noticed).
test("the pinned tools match the Tauri CLI in package-lock.json", () => {
  const lock = JSON.parse(readFileSync("package-lock.json", "utf8"));
  const cli = lock.packages["node_modules/@tauri-apps/cli"].version;
  assert.match(script, new RegExp(`^TAURI_CLI_VERSION=${cli.replaceAll(".", "\\.")}$`, "m"));
});

function zip(directory, name, files) {
  const source = join(directory, `src-${name}`);
  for (const [path, body] of Object.entries(files)) {
    mkdirSync(join(source, path, ".."), { recursive: true });
    writeFileSync(join(source, path), body);
  }
  const archive = join(directory, `${name}.zip`);
  const made = spawnSync("zip", ["-qr", archive, "."], { cwd: source });
  assert.equal(made.status, 0, "zip is installed");
  return archive;
}

// Every file under a folder, by its path relative to it, with its text.
function snapshot(root, prefix = "") {
  if (!existsSync(join(root, prefix))) return {};
  const files = {};
  for (const entry of readdirSync(join(root, prefix), { withFileTypes: true })) {
    const path = prefix ? `${prefix}/${entry.name}` : entry.name;
    if (entry.isDirectory()) Object.assign(files, snapshot(root, path));
    else files[path] = readFileSync(join(root, path), "utf8");
  }
  return files;
}

const sha = (algorithm, path) => createHash(algorithm).update(readFileSync(path)).digest("hex");

// Runs the script against a fake `gh` that serves local fixture files, failing the first
// `failures` attempts of every download, and records each call.
function fetchTools({ failures = 0, corruptNsis = false, existing = {} } = {}) {
  const directory = mkdtempSync(join(tmpdir(), "ofm-bundler-tools-"));
  try {
    const nsisZip = zip(directory, "nsis", { "nsis-3.11/makensis.exe": "nsis", "nsis-3.11/Include/MUI2.nsh": "mui" });
    const wixZip = zip(directory, "wix", { "candle.exe": "candle", "light.exe": "light" });
    const dll = join(directory, "nsis_tauri_utils.dll");
    writeFileSync(dll, "utils");
    const tools = join(directory, "tools");
    for (const [path, body] of Object.entries(existing)) {
      mkdirSync(join(tools, path, ".."), { recursive: true });
      writeFileSync(join(tools, path), body);
    }
    const bin = join(directory, "bin");
    mkdirSync(bin);
    for (const tool of ["bash", "unzip", "sha1sum", "sha256sum", "mkdir", "mv", "rm", "mktemp", "cp", "tr", "cut", "cat", "basename", "dirname"]) {
      // From the system directories only, never the caller's PATH: a wrapper earlier on PATH (an
      // rm guard in a sandbox, a shim) would be linked in and fail inside the stripped PATH.
      const found = ["/usr/bin", "/bin"].map((directory) => join(directory, tool)).find((path) => existsSync(path));
      if (found) symlinkSync(found, join(bin, tool));
    }
    writeFileSync(join(bin, "sleep"), "#!/bin/bash\nexit 0\n");
    chmodSync(join(bin, "sleep"), 0o755);
    const calls = join(directory, "calls");
    writeFileSync(calls, "");
    writeFileSync(join(bin, "gh"), `#!/bin/bash
printf '%s\\n' "$*" >> "$FIXTURE_CALLS"
[[ "$1 $2" == "release download" ]] || exit 8
asset=""; out=""
for ((i=1;i<=$#;i++)); do
  j=$((i+1))
  [[ "\${!i}" == "--pattern" ]] && asset="\${!j}"
  [[ "\${!i}" == "-O" ]] && out="\${!j}"
done
count_file="$FIXTURE_DIR/count-$asset"
count=$(( $(cat "$count_file" 2>/dev/null || echo 0) + 1 ))
echo "$count" > "$count_file"
(( count > FIXTURE_FAILURES )) || { echo "HTTP 502" >&2; exit 1; }
case "$asset" in
  nsis-3.11.zip) cp "$FIXTURE_NSIS" "$out"; [[ "$FIXTURE_CORRUPT" == 1 ]] && echo "<html>rate limited</html>" > "$out" ;;
  wix314-binaries.zip) cp "$FIXTURE_WIX" "$out" ;;
  nsis_tauri_utils.dll) cp "$FIXTURE_DLL" "$out" ;;
  *) exit 7 ;;
esac
exit 0
`);
    chmodSync(join(bin, "gh"), 0o755);
    const result = spawnSync("/bin/bash", ["scripts/fetch-windows-bundler-tools.sh", tools], {
      encoding: "utf8",
      env: {
        PATH: bin,
        FIXTURE_CALLS: calls,
        FIXTURE_DIR: directory,
        FIXTURE_FAILURES: String(failures),
        FIXTURE_CORRUPT: corruptNsis ? "1" : "0",
        FIXTURE_NSIS: nsisZip,
        FIXTURE_WIX: wixZip,
        FIXTURE_DLL: dll,
        NSIS_SHA1: sha("sha1", nsisZip),
        NSIS_TAURI_UTILS_SHA1: sha("sha1", dll),
        WIX_SHA256: sha("sha256", wixZip),
      },
    });
    // Read before the finally below removes the folder.
    const files = snapshot(tools);
    const has = (path) => Object.keys(files).some((file) => file === path || file.startsWith(`${path}/`));
    const read = (path) => files[path];
    const recorded = readFileSync(calls, "utf8").trim().split("\n").filter(Boolean);
    return { ...result, has, read, calls: recorded };
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
}

// Given an empty tools folder, when the tools are fetched, then NSIS (with Tauri's plugin) and WiX
// sit where tauri-bundler looks for them, and every download went through the authenticated gh.
test("an empty folder gets NSIS and WiX where the bundler looks", () => {
  const result = fetchTools();
  assert.equal(result.status, 0, result.stderr);
  assert.ok(result.has("NSIS/makensis.exe"));
  assert.ok(result.has("NSIS/Include/MUI2.nsh"));
  assert.ok(result.has("NSIS/Plugins/x86-unicode/additional/nsis_tauri_utils.dll"));
  assert.ok(result.has("WixTools314/candle.exe"));
  assert.ok(!result.has("nsis-3.11"));
  const assets = result.calls.map((call) => call.match(/--pattern (\S+)/)?.[1]);
  assert.deepEqual(assets, ["nsis-3.11.zip", "nsis_tauri_utils.dll", "wix314-binaries.zip"]);
  assert.ok(result.calls.every((call) => call.startsWith("release download ")));
});

// Given a download that fails twice and then succeeds, when the tools are fetched, then it retries.
test("a failed download is retried", () => {
  const result = fetchTools({ failures: 2 });
  assert.equal(result.status, 0, result.stderr);
  assert.ok(result.has("NSIS/makensis.exe"));
});

// Given a download that is never the real zip (an error page), when the tools are fetched, then
// nothing is installed from it and the script fails, so the bundler downloads NSIS itself.
test("a download with the wrong hash is never installed", () => {
  const result = fetchTools({ corruptNsis: true });
  assert.notEqual(result.status, 0);
  assert.ok(!result.has("NSIS"));
  assert.match(result.stderr, /nsis-3\.11\.zip/);
});

// Given tools a cache already restored, when the script runs, then it downloads nothing.
test("tools already in place are not downloaded again", () => {
  const result = fetchTools({
    existing: {
      "NSIS/makensis.exe": "cached",
      "NSIS/Plugins/x86-unicode/additional/nsis_tauri_utils.dll": "cached",
      "WixTools314/candle.exe": "cached",
    },
  });
  assert.equal(result.status, 0, result.stderr);
  assert.deepEqual(result.calls, []);
  assert.equal(result.read("NSIS/makensis.exe"), "cached");
});
NODE
