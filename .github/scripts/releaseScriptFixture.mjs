// Test support: run a release script the way a workflow step does, as a child process with a fake
// `gh` first on PATH and its own GITHUB_OUTPUT file. A test then sees the command's exit status and
// the step outputs the workflow reads, not just the function behind them.
//
// The fake answers the release calls these scripts make (list, read, create, update, delete, and a
// tag's lookup) from a
// list of releases kept in a file, so a write shows up in the next read. Any other call fails
// loudly, so a script that starts making a new call cannot pass by accident.

import { spawnSync } from "node:child_process";
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const SCRIPTS = dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = join(SCRIPTS, "../..");

// CommonJS, extensionless: the temporary directory has no package.json to make it a module.
const FAKE_GH = String.raw`
const fs = require("node:fs");
const state = process.env.FAKE_GH_RELEASES;
const releases = JSON.parse(fs.readFileSync(state, "utf8"));
const args = process.argv.slice(2);
fs.appendFileSync(process.env.FAKE_GH_CALLS, JSON.stringify(args) + "\n");
const fail = (message) => {
  process.stderr.write(message + "\n");
  process.exit(1);
};
if (args[0] !== "api") fail("fake gh: only api calls are answered: " + args.join(" "));
let method = "GET";
let path = null;
const fields = {};
for (let index = 1; index < args.length; index++) {
  const arg = args[index];
  if (arg === "--method" || arg === "-X") method = args[++index];
  else if (arg === "-f" || arg === "-F") {
    const [name, ...rest] = args[++index].split("=");
    const value = rest.join("=");
    fields[name] =
      arg === "-f" ? value : value === "true" ? true : value === "false" ? false : /^\d+$/.test(value) ? Number(value) : value;
  } else if (arg === "-H" || arg === "--input" || arg === "--jq" || arg === "-q") index++;
  else if (!arg.startsWith("-") && path === null) path = arg;
}
const save = () => fs.writeFileSync(state, JSON.stringify(releases));
const tags = JSON.parse(process.env.FAKE_GH_TAGS || "{}");
const tagRef = /^repos\/[^/]+\/[^/]+\/git\/ref\/tags\/(.+)$/.exec(path);
if (tagRef) {
  if (!tags[tagRef[1]]) fail("gh: Not Found (HTTP 404)");
  process.stdout.write(JSON.stringify({ ref: "refs/tags/" + tagRef[1], object: { sha: tags[tagRef[1]], type: "commit" } }));
  process.exit(0);
}
const list = /^repos\/[^/]+\/[^/]+\/releases(\?.*)?$/.exec(path);
const one = /^repos\/[^/]+\/[^/]+\/releases\/(\d+)$/.exec(path);
if (list && method === "GET") {
  process.stdout.write(JSON.stringify(args.includes("--slurp") ? [releases] : releases));
} else if (list && method === "POST") {
  const release = { id: 9000 + releases.length, assets: [], draft: false, prerelease: false, ...fields };
  releases.push(release);
  save();
  process.stdout.write(JSON.stringify(release));
} else if (one) {
  const release = releases.find((candidate) => String(candidate.id) === one[1]);
  if (!release) fail("gh: Not Found (HTTP 404)");
  if (method === "GET") process.stdout.write(JSON.stringify(release));
  else if (method === "PATCH") {
    Object.assign(release, fields);
    save();
    process.stdout.write(JSON.stringify(release));
  } else if (method === "DELETE") {
    releases.splice(releases.indexOf(release), 1);
    save();
  } else fail("fake gh: unanswered " + method + " " + path);
} else fail("fake gh: unanswered " + method + " " + path);
`;

/**
 * Run `.github/scripts/<script> ...args` with `releases` on the fake GitHub (and `tags`, each a
 * lightweight tag's commit), `version` as the
 * committed tauri.conf.json version, and `env` added to a minimal environment. Returns the exit
 * status, stdout and stderr, the step outputs, every gh call's arguments, and the releases as the
 * run left them.
 */
export function runReleaseScript(
  script,
  args,
  { releases = [], tags = {}, version, env = {} } = {},
) {
  const directory = mkdtempSync(join(tmpdir(), "ofm-release-script-"));
  try {
    const bin = join(directory, "bin");
    mkdirSync(bin);
    writeFileSync(join(bin, "gh"), `#!${process.execPath}\n${FAKE_GH}`);
    chmodSync(join(bin, "gh"), 0o755);
    const config = JSON.parse(readFileSync(join(REPO_ROOT, "src-tauri/tauri.conf.json"), "utf8"));
    if (version !== undefined) config.version = version;
    mkdirSync(join(directory, "src-tauri"));
    writeFileSync(join(directory, "src-tauri/tauri.conf.json"), JSON.stringify(config));
    const files = {
      releases: join(directory, "releases.json"),
      calls: join(directory, "calls.jsonl"),
      output: join(directory, "output"),
    };
    writeFileSync(files.releases, JSON.stringify(releases));
    writeFileSync(files.calls, "");
    writeFileSync(files.output, "");
    const result = spawnSync(process.execPath, [join(SCRIPTS, script), ...args], {
      cwd: directory,
      encoding: "utf8",
      // Only what is named here: a real GH_TOKEN or GITHUB_OUTPUT must never reach the child.
      env: {
        PATH: bin,
        HOME: directory,
        GITHUB_REPOSITORY: "fixture/project",
        GITHUB_OUTPUT: files.output,
        FAKE_GH_RELEASES: files.releases,
        FAKE_GH_CALLS: files.calls,
        FAKE_GH_TAGS: JSON.stringify(tags),
        ...env,
      },
    });
    const lines = (file) => readFileSync(file, "utf8").split("\n").filter(Boolean);
    return {
      status: result.status,
      stdout: result.stdout,
      stderr: result.stderr,
      outputs: Object.fromEntries(
        lines(files.output).map((line) => line.split(/=(.*)/s).slice(0, 2)),
      ),
      calls: lines(files.calls).map((line) => JSON.parse(line)),
      releases: JSON.parse(readFileSync(files.releases, "utf8")),
    };
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
}
