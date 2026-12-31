// @vitest-environment node
import assert from "node:assert/strict";
import { retryNightly } from "./retry-nightly.mjs";

// The same cases run in the frontend suite and with node --test in a checkout without packages.
const { test } = process.env.VITEST ? await import("vitest") : await import("node:test");

const repo = "openfootmanager/openfootmanager";
const path = `repos/${repo}/actions/runs/52946447462`;
const failed = {
  path: ".github/workflows/nightly-tauri-action.yml",
  run_attempt: 1,
  status: "completed",
  conclusion: "failure",
  event: "schedule",
};
const unassigned = {
  name: "publish-tauri-nightly (macos-latest, --target x86_64-apple-darwin)",
  conclusion: "cancelled",
  runner_name: "",
  steps: [],
};
const jobs = [
  { name: "verify / backend", conclusion: "success" },
  unassigned,
  { name: "finalize-nightly", conclusion: "skipped" },
  { name: "discard-unfinished-nightly", conclusion: "success" },
];

async function simulate(options = {}) {
  const { run = failed, pages = [jobs] } = options;
  const { after = run, attempt = run.run_attempt } = options;
  const effects = [];
  const gh = (args) => {
    const call = args.join(" ");
    if (call === `api --method GET ${path}`) {
      return JSON.stringify(effects.length ? after : run);
    }
    if (call === `api --paginate --slurp ${path}/attempts/${attempt}/jobs?per_page=100`) {
      const count = pages.flat().length;
      return JSON.stringify(pages.map((page) => ({ total_count: count, jobs: page })));
    }
    if (call === `api --method POST ${path}/rerun`) {
      effects.push("rerun all jobs");
      return "";
    }
    throw new Error(`Unexpected gh call: ${call}`);
  };
  const sleep = async (ms) => {
    await Promise.resolve();
    effects.push(ms);
  };
  await retryNightly(gh, sleep, {
    GITHUB_REPOSITORY: repo,
    NIGHTLY_RUN_ID: "52946447462",
    NIGHTLY_RUN_ATTEMPT: String(attempt),
  });
  return effects;
}

/** Given run 52946447462, when only Intel lacked a machine, then wait and rebuild every platform. */
test("a scheduled nightly waits ten minutes and reruns all jobs", async () => {
  assert.deepEqual(await simulate(), [600_000, "rerun all jobs"]);
});

/** Given a manual run, when two builds still lack machines on attempt two, then try once more. */
test("a manual nightly can retry two unassigned builds together on attempt two", async () => {
  const run = { ...failed, event: "workflow_dispatch", run_attempt: 2 };
  const other = {
    ...unassigned,
    name: "publish-tauri-nightly (macos-15-intel, x86_64-apple-darwin)",
    runner_name: null,
  };
  assert.deepEqual(await simulate({ run, pages: [jobs, [other]] }), [600_000, "rerun all jobs"]);
});

/** Given two retries, when a machine is still missing, then there is no fourth attempt. */
test("the third attempt is final", async () => {
  assert.deepEqual(await simulate({ run: { ...failed, run_attempt: 3 } }), []);
});

/** Given a person cancels while queued, when even the job looks unassigned, then it stays cancelled. */
test("a cancelled run stays cancelled even before a machine starts", async () => {
  assert.deepEqual(await simulate({ run: { ...failed, conclusion: "cancelled" } }), []);
});

/** Given a working runner, when its build fails beside an unassigned one, then the failure stands. */
test("a build that started and failed blocks the retry", async () => {
  const build = { ...unassigned, conclusion: "failure", runner_name: "Mac", steps: [{}] };
  assert.deepEqual(await simulate({ pages: [[...jobs, build]] }), []);
});

/** Given a missed machine, when another page includes a failed test, then the failure stands. */
test("a failed test on a later page blocks the retry", async () => {
  const verify = { name: "verify / frontend", conclusion: "failure" };
  assert.deepEqual(await simulate({ pages: [jobs, [verify]] }), []);
});

/** Given a cancelled job, when any part of the missing machine evidence fails, then leave it alone. */
for (const [reason, change] of [
  ["a runner name", { runner_name: "GitHub Actions 1" }],
  ["a recorded step", { steps: [{ name: "Set up job" }] }],
  ["a failure conclusion", { conclusion: "failure" }],
  ["a job outside the build matrix", { name: "verify / backend" }],
  ["missing step data", { steps: undefined }],
  ["missing runner data", { runner_name: undefined }],
]) {
  test(`the retry stops on ${reason}`, async () => {
    assert.deepEqual(await simulate({ pages: [[...jobs, { ...unassigned, ...change }]] }), []);
  });
}

/** Given only successes and skips, when the jobs are read, then there is no build to retry. */
test("a retry needs at least one unassigned build", async () => {
  assert.deepEqual(await simulate({ pages: [jobs.filter((job) => job !== unassigned)] }), []);
});

/** Given a stable run, when it has the same job results, then the retry refuses its workflow. */
test("the retry refuses a stable workflow", async () => {
  const run = { ...failed, path: ".github/workflows/tauri-action.yml", event: "workflow_dispatch" };
  assert.deepEqual(await simulate({ run }), []);
});

/** Given another trigger, when the jobs look eligible, then the retry still ignores that event. */
test("a push cannot start a retry", async () => {
  assert.deepEqual(await simulate({ run: { ...failed, event: "push" } }), []);
});

/** Given a delayed notification, when a newer attempt has already failed, then ignore the old one. */
test("a stale attempt never starts a wait", async () => {
  assert.deepEqual(await simulate({ run: { ...failed, run_attempt: 2 }, attempt: 1 }), []);
});

/** Given a manual rerun during the wait, when it also fails, then leave it to its own event. */
test("a newer attempt during the wait prevents a duplicate rerun", async () => {
  assert.deepEqual(await simulate({ after: { ...failed, run_attempt: 2 } }), [600_000]);
});
