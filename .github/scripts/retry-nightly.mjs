import { setTimeout as wait } from "node:timers/promises";
import { pathToFileURL } from "node:url";
import { api, ghCli } from "./gh.mjs";

function isFailedNightly(run, attempt) {
  // GitHub cancelled the unassigned job in run 52946447462 but marked the run as failed.
  // A person cancelling the run (42639888029) leaves the run itself cancelled.
  return (
    run.path === ".github/workflows/nightly-tauri-action.yml" &&
    ["schedule", "workflow_dispatch"].includes(run.event) &&
    run.status === "completed" &&
    run.conclusion === "failure" &&
    run.run_attempt === attempt
  );
}

function onlyMissingMachines(gh, path, attempt) {
  const jobsPath = `${path}/attempts/${attempt}/jobs?per_page=100`;
  const pages = JSON.parse(gh(["api", "--paginate", "--slurp", jobsPath]));
  const jobs = pages.flatMap((page) => page.jobs);
  if (jobs.length !== pages[0]?.total_count) throw new Error("Incomplete nightly job list");

  const problems = jobs.filter((job) => !["success", "skipped"].includes(job.conclusion));
  return (
    problems.length > 0 &&
    problems.every(
      (job) =>
        job.name.startsWith("publish-tauri-nightly (") &&
        job.conclusion === "cancelled" &&
        (job.runner_name === "" || job.runner_name === null) &&
        Array.isArray(job.steps) &&
        job.steps.length === 0,
    )
  );
}

export async function retryNightly(gh, sleep, env) {
  const id = env.NIGHTLY_RUN_ID;
  const attempt = Number(env.NIGHTLY_RUN_ATTEMPT);
  if (!/^[1-9]\d*$/.test(id) || !Number.isInteger(attempt) || attempt < 1) {
    throw new Error("Expected a nightly run id and attempt");
  }
  if (attempt >= 3) return "Reached the limit of three attempts.";

  const path = `repos/${env.GITHUB_REPOSITORY}/actions/runs/${id}`;
  const stillFailed = () => isFailedNightly(api(gh, "GET", path), attempt);
  if (!stillFailed() || !onlyMissingMachines(gh, path, attempt)) {
    return "No retry for this run.";
  }

  // The Arm build in run 52946447462 waited ten minutes for a machine. Give the queue
  // that long to clear, then check whether someone already started another attempt.
  console.log(`Waiting ten minutes before retrying nightly ${id}.`);
  await sleep(600_000);
  if (!stillFailed()) return "The run changed during the wait.";

  // The discard job removed the draft. Retrying just the failed jobs would reuse its id.
  api(gh, "POST", `${path}/rerun`);
  return `Requested attempt ${attempt + 1} of nightly ${id}.`;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  console.log(await retryNightly(ghCli, wait, process.env));
}
