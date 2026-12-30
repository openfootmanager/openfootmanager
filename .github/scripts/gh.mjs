// The release scripts' one way to GitHub: the `gh` CLI, and the workflow's step outputs. Shared so
// the two scripts that talk to releases (nightly-releases.mjs, updater-release.mjs) send fields and
// read errors the same way. Their tests pass a fake in place of `ghCli`.

import { execFileSync } from "node:child_process";
import { appendFileSync } from "node:fs";

/** Run `gh`, with `input` on stdin when given. */
export function ghCli(args, input) {
  return execFileSync("gh", args, { encoding: "utf8", input, maxBuffer: 256 * 1024 * 1024 });
}

export const isNotFound = (error) => /HTTP 404/.test(`${error.stderr ?? ""}${error.message ?? ""}`);

/**
 * A REST call with JSON fields. A string goes as `-f` (sent as a string), anything else as `-F`
 * (typed: true/false become booleans, digits a number), which is what the API's schema expects.
 */
export function api(gh, method, path, fields = {}) {
  const args = ["api", "--method", method, path];
  for (const [name, value] of Object.entries(fields)) {
    args.push(typeof value === "string" ? "-f" : "-F", `${name}=${value}`);
  }
  const out = gh(args);
  return out.trim() ? JSON.parse(out) : null;
}

/** Every release, drafts included (only the token's own repository shows drafts), every page. */
export function listReleases(gh, repo) {
  return JSON.parse(
    gh(["api", "--paginate", "--slurp", `repos/${repo}/releases?per_page=100`]),
  ).flat();
}

/** A step output, for `steps.<id>.outputs.<name>`, echoed to the log too. */
export function output(name, value) {
  if (process.env.GITHUB_OUTPUT) appendFileSync(process.env.GITHUB_OUTPUT, `${name}=${value}\n`);
  console.log(`${name}=${value}`);
}

export function required(name) {
  const value = process.env[name];
  if (!value) throw new Error(`${name} is required`);
  return value;
}
