#!/usr/bin/env node
// The nightly's GitHub releases, from the draft every platform uploads to, to how many are kept.
//
//   node .github/scripts/nightly-releases.mjs should-build             (GITHUB_SHA)
//   node .github/scripts/nightly-releases.mjs create-draft             (RELEASE_TAG, RELEASE_NAME, RELEASE_BODY, GITHUB_SHA)
//   node .github/scripts/nightly-releases.mjs assert-draft <release id>
//   node .github/scripts/nightly-releases.mjs publish <release id>     (RELEASE_NAME, RELEASE_BODY)
//   node .github/scripts/nightly-releases.mjs newest-nightly <release id>
//   node .github/scripts/nightly-releases.mjs sweep-drafts
//   node .github/scripts/nightly-releases.mjs discard <release id>
//   node .github/scripts/nightly-releases.mjs retention
//   node .github/scripts/nightly-releases.mjs cleanup [plan.json]      dry run: prints the list, writes the plan
//   node .github/scripts/nightly-releases.mjs cleanup --apply plan.json
//
// Every command needs GITHUB_REPOSITORY and an authenticated `gh` (GH_TOKEN). Outputs for the
// workflow go to $GITHUB_OUTPUT.
//
// Why one draft, made once: each matrix leg used to pass tauri-action a tag name, and tauri-action
// creates the release when none exists. Two legs finishing together each found none and each made
// one, so a tag got two drafts holding half the installers each, and finalize published whichever
// `gh release edit <tag>` found. Now the draft is created before any leg starts and every leg
// uploads to it by id; with only a releaseId, tauri-action never creates a release.

import { readFileSync, writeFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { api, ghCli, isNotFound, output, required } from "./gh.mjs";
import { KEEP, NIGHTLY_TAG } from "./update-nightly-history.mjs";

/** The rolling `nightly` tag and the `nightly-develop-<date>-<sha>` tags that came before per-build tags. */
const LEGACY_NIGHTLY_TAG = /^nightly(?:-develop-\d{4}-\d{2}-\d{2}-[0-9a-f]{7,40})?$/;

/** Retention deletes this many at most; more means the one-time clean-up has not run yet. */
export const MAX_AUTOMATIC_DELETIONS = 5;

/** A draft younger than this may belong to a build still running, so the clean-up leaves it. */
const DRAFT_GRACE_HOURS = 6;

/** One entry per matrix leg and installer, as tauri-action names them. */
const REQUIRED_INSTALLERS = [
  ["macOS arm64", /_aarch64\.dmg$/],
  ["macOS arm64", /_aarch64\.app\.tar\.gz$/],
  ["macOS x64", /_x64\.dmg$/],
  ["macOS x64", /_x64\.app\.tar\.gz$/],
  ["Linux x64", /_amd64\.AppImage$/],
  ["Linux x64", /_amd64\.deb$/],
  ["Linux x64", /\.x86_64\.rpm$/],
  ["Linux arm64", /_aarch64\.AppImage$/],
  ["Linux arm64", /_arm64\.deb$/],
  ["Linux arm64", /\.aarch64\.rpm$/],
  // NSIS only: the MSI bundler refuses a pre-release version such as 0.3.0-nightly.412, so
  // Windows nightlies no longer build one (#583, C3). Older nightlies that have an MSI still pass.
  ["Windows", /_x64-setup\.exe$/],
];

/** Each installer the release lacks, as "<platform> (<pattern>)". */
export function missingPlatforms(assetNames) {
  return REQUIRED_INSTALLERS.filter(
    ([, pattern]) => !assetNames.some((name) => pattern.test(name)),
  ).map(([platform, pattern]) => `${platform} (${pattern.source})`);
}

const assetNames = (release) => release.assets.map((asset) => asset.name);
const isPublishedNightly = (release) => !release.draft && NIGHTLY_TAG.test(release.tag_name);
const newestPublishedFirst = (a, b) => b.published_at.localeCompare(a.published_at);

/** Build unless the newest published nightly was built from this commit. */
/**
 * Build unless the newest published nightly's tag points at this commit. `commitOf(tag)` is the
 * commit the tag points at (null when it cannot be read). Not the sha in the tag's name: a manual
 * override can name one commit and build another. Unreadable means build, rather than skip a
 * night on a guess.
 */
export function shouldBuild(releases, sha, commitOf) {
  const [newest] = releases.filter(isPublishedNightly).sort(newestPublishedFirst);
  if (!newest) return { build: true, reason: "no published nightly yet" };
  const builtFrom = commitOf(newest.tag_name);
  if (!builtFrom) return { build: true, reason: `cannot read the commit of ${newest.tag_name}` };
  return builtFrom === sha
    ? { build: false, reason: `develop has not moved since ${newest.tag_name}` }
    : { build: true, reason: `develop moved since ${newest.tag_name}` };
}

/**
 * Whether the nightly `id` is the newest published nightly (#1552): true while no published
 * nightly is newer, by the order the schedule and retention use (publication time). Every nightly
 * sends its metadata (its own manifest, checksums and history entry); only the newest moves the
 * website's latest nightly. A re-run of an older nightly's finalize would otherwise roll it back
 * until the next one, the way the nightly feed is kept from moving backward.
 */
export function newestNightly(releases, id) {
  const nightly = releases.find((release) => String(release.id) === String(id));
  const [newest] = releases.filter(isPublishedNightly).sort(newestPublishedFirst);
  // Older only when both have a publication time: a list read just after the publish can still
  // show this nightly as a draft, and a nightly that cannot be shown to be older sends.
  const isOlder = Boolean(
    nightly?.published_at && newest?.published_at && newest.published_at > nightly.published_at,
  );
  if (!isOlder) {
    return {
      newest: true,
      reason: `no published nightly is newer than ${nightly?.tag_name ?? id}`,
    };
  }
  return {
    newest: false,
    reason: `${newest.tag_name} is newer than ${nightly.tag_name}: its metadata stays the latest`,
  };
}

/**
 * Why a nightly may not carry `tag`, or null if it may. A nightly is tagged
 * nightly-<date>-<the first 7 characters of the commit built>, manual overrides included: only that
 * namespace can be discarded when a run fails, and the schedule and the history read the sha in
 * the tag as the commit the nightly was built from.
 */
export function nightlyTagProblem(tag, sha) {
  if (!NIGHTLY_TAG.test(tag)) {
    return `${tag} is not a nightly tag; a nightly is tagged nightly-<date>-<sha>, e.g. nightly-20261202-${sha.slice(0, 7)}`;
  }
  const named = tag.split("-").at(-1);
  if (named !== sha.slice(0, 7)) {
    return `${tag} names commit ${named}, but this run builds ${sha.slice(0, 7)}; use nightly-<date>-${sha.slice(0, 7)}`;
  }
  return null;
}

// ---- GitHub, through gh -------------------------------------------------------------------------

/** The release with this id, or null if there is none. */
function releaseById(gh, repo, id) {
  try {
    return api(gh, "GET", `repos/${repo}/releases/${id}`);
  } catch (error) {
    if (isNotFound(error)) return null;
    throw error;
  }
}

/** Delete by id or ref; true when it was there, false when it was already gone. */
function remove(gh, path) {
  try {
    api(gh, "DELETE", path);
    return true;
  } catch (error) {
    if (isNotFound(error)) return false;
    throw error;
  }
}

/** The commit a tag points at (through an annotated tag object), or null if it cannot be read. */
function tagCommit(gh, repo, tag) {
  try {
    let object = api(gh, "GET", `repos/${repo}/git/ref/tags/${tag}`).object;
    while (object.type === "tag")
      object = api(gh, "GET", `repos/${repo}/git/tags/${object.sha}`).object;
    return object.type === "commit" ? object.sha : null;
  } catch {
    return null;
  }
}

/** Every release, drafts included (only the token's own repository shows drafts). */
function listReleases(gh, repo) {
  const pages = JSON.parse(
    gh(["api", "--paginate", "--slurp", `repos/${repo}/releases?per_page=100`]),
  );
  return pages.flat();
}

/** The draft every platform of this build uploads to. Returns its id. */
export function createDraft(gh, { repo, tag, sha, name, body }) {
  // The nightly build carries the nightly identity (tauri.nightly.conf.json), so a stable tag is
  // never built here, and a stable draft (its installers, its notes) is never this job's to touch.
  if (tag.startsWith("v")) {
    throw new Error(`${tag} is a stable tag; the stable workflow (tauri-action.yml) builds it`);
  }
  // prepare-nightly refuses these first; checked again so no caller can make an undiscardable draft.
  const problem = nightlyTagProblem(tag, sha);
  if (problem) throw new Error(problem);
  const sameTag = listReleases(gh, repo).filter((release) => release.tag_name === tag);
  if (sameTag.some((release) => !release.draft)) {
    throw new Error(`${tag} is already published; refusing to build it again`);
  }
  // Left by an earlier attempt at this build (or two, from the race this replaces).
  for (const draft of sameTag) remove(gh, `repos/${repo}/releases/${draft.id}`);
  const created = api(gh, "POST", `repos/${repo}/releases`, {
    tag_name: tag,
    target_commitish: sha,
    name,
    body,
    draft: true,
    prerelease: true,
  });
  return created.id;
}

/** A platform uploads only to a release that is still a draft. */
export function assertDraft(gh, repo, id) {
  const release = releaseById(gh, repo, id);
  if (!release) throw new Error(`Release ${id} does not exist; was it discarded? Re-run all jobs.`);
  if (!release.draft)
    throw new Error(`Release ${id} (${release.tag_name}) is not a draft; refusing to upload`);
}

/** Refuse unless every platform's installers are on the release. */
export function checkAssets(gh, repo, id) {
  const release = releaseById(gh, repo, id);
  if (!release) throw new Error(`Release ${id} does not exist`);
  const missing = missingPlatforms(assetNames(release));
  if (missing.length > 0) {
    throw new Error(
      `${release.tag_name} is missing installers, so it stays a draft:\n  - ${missing.join("\n  - ")}\n` +
        "Re-run all jobs (not only the failed ones) to rebuild every platform.",
    );
  }
  return release;
}

/** Publish the draft, only once every platform's installers are on it. */
export function publishDraft(gh, { repo, id, name, body }) {
  checkAssets(gh, repo, id);
  // GitHub creates the tag now, at the commit the draft was created for.
  api(gh, "PATCH", `repos/${repo}/releases/${id}`, { name, body, draft: false, prerelease: true });
}

/** Delete this run's release if it is still a nightly draft; anything else is left alone. */
export function discardDraft(gh, repo, id) {
  const release = releaseById(gh, repo, id);
  if (!release) return `Release ${id} is already gone.`;
  if (!NIGHTLY_TAG.test(release.tag_name))
    return `${release.tag_name} is not a nightly tag; leaving it.`;
  if (!release.draft) return `${release.tag_name} is published; leaving it.`;
  // A draft has no git tag yet, and another release may own the tag name, so only the release goes.
  remove(gh, `repos/${repo}/releases/${id}`);
  return `Removed the unfinished nightly draft ${release.tag_name} (${id}).`;
}

/** Nightly drafts older than the grace a running build gets: left by runs that never finished. */
function staleDrafts(releases, now) {
  const graceStart = now.getTime() - DRAFT_GRACE_HOURS * 3_600_000;
  return releases.filter(
    (release) =>
      release.draft &&
      NIGHTLY_TAG.test(release.tag_name) &&
      Date.parse(release.created_at) < graceStart,
  );
}

/**
 * Delete the nightly drafts earlier runs left, each by its id (#1602). A run's own discard job
 * should have removed its draft, but GitHub skipped that job on run 852, whose macOS legs never
 * got a runner; run before each new draft, this removes such a draft by the next nightly whatever
 * the job results said. A draft whose tag exists is left for a person: something published it
 * once. Returns what it did, a line each.
 */
export function sweepStaleDrafts(gh, repo, { now = new Date() } = {}) {
  return staleDrafts(listReleases(gh, repo), now).map((draft) => {
    const tagged = hasTag(gh, repo, draft.tag_name);
    if (tagged === null)
      return `Could not check whether ${draft.tag_name} has a git tag; leaving its draft (${draft.id}).`;
    if (tagged)
      return `${draft.tag_name} has a git tag; leaving its draft (${draft.id}) for a person.`;
    return discardDraft(gh, repo, draft.id);
  });
}

/** Whether the tag exists: only a 404 means it does not; any other failure is null, unknown. */
function hasTag(gh, repo, tag) {
  try {
    api(gh, "GET", `repos/${repo}/git/ref/tags/${tag}`);
    return true;
  } catch (error) {
    return isNotFound(error) ? false : null;
  }
}

// ---- What is kept --------------------------------------------------------------------------------

const deletion = (release, reason, detail = "") => ({
  id: release.id,
  tag: release.tag_name,
  draft: release.draft,
  deleteTag: !release.draft,
  reason,
  detail,
});

/** The published per-build nightlies beyond the newest KEEP. */
export function retentionPlan(releases, keep = KEEP) {
  const published = releases.filter(isPublishedNightly).sort(newestPublishedFirst);
  return { deletions: published.slice(keep).map((release) => deletion(release, "beyond-30")) };
}

/**
 * Run each deletion: the release by id, then (if published) its tag, but the tag only when this
 * call removed the release. A release already gone may have had its tag reused by a rebuild.
 */
function applyDeletion(gh, repo, entry) {
  const releaseRemoved = remove(gh, `repos/${repo}/releases/${entry.id}`);
  if (releaseRemoved && entry.deleteTag) remove(gh, `repos/${repo}/git/refs/tags/${entry.tag}`);
  return releaseRemoved;
}

/**
 * Keep the newest KEEP published nightlies. A handful over is the daily case; more means the
 * one-time clean-up has not run, and that list is for a person to review, so nothing is deleted.
 */
export function runRetention(gh, repo) {
  const { deletions } = retentionPlan(listReleases(gh, repo));
  if (deletions.length > MAX_AUTOMATIC_DELETIONS) {
    return {
      deleted: [],
      refused: `${deletions.length} published nightlies are over the limit of ${KEEP}; run the one-time clean-up (nightly-releases.mjs cleanup) instead.`,
    };
  }
  const deleted = deletions
    .filter((entry) => applyDeletion(gh, repo, entry))
    .map((entry) => entry.tag);
  return { deleted };
}

/**
 * The one-time clean-up: old nightly drafts, published nightlies missing platforms, published
 * nightlies beyond the newest KEEP complete ones, and the legacy nightly tags. Never a stable
 * release, never a draft young enough to belong to a running build. Refuses until the newest
 * published nightly is complete, the proof that the fixed workflow has published one.
 */
export function cleanupPlan(releases, { now = new Date(), keep = KEEP } = {}) {
  const nightly = releases.filter((release) => NIGHTLY_TAG.test(release.tag_name));
  const published = nightly.filter((release) => !release.draft).sort(newestPublishedFirst);
  if (!published[0] || missingPlatforms(assetNames(published[0])).length > 0) {
    throw new Error(
      `The newest published nightly (${published[0]?.tag_name ?? "none"}) is not complete; wait for the fixed workflow to publish a complete one.`,
    );
  }

  const deletions = staleDrafts(releases, now).map((release) =>
    deletion(release, "draft", `${release.assets.length} assets`),
  );
  const complete = [];
  for (const release of published) {
    const missing = missingPlatforms(assetNames(release));
    if (missing.length > 0)
      deletions.push(deletion(release, "incomplete", `missing ${missing.join(", ")}`));
    else complete.push(release);
  }
  deletions.push(...complete.slice(keep).map((release) => deletion(release, "beyond-30")));
  for (const release of releases) {
    if (!release.draft && LEGACY_NIGHTLY_TAG.test(release.tag_name))
      deletions.push(deletion(release, "legacy"));
  }
  return { deletions, kept: complete.slice(0, keep).map((release) => release.tag_name) };
}

/**
 * Delete exactly the reviewed plan. Each release is read again first: one whose tag or draft state
 * changed since the review is skipped. One already gone counts as done, and nothing of it is
 * touched (not its tag, which a rebuild may have reused), so a re-run is safe.
 */
export function applyCleanup(gh, repo, plan) {
  const outcome = { deleted: [], skipped: [], gone: [] };
  for (const entry of plan.deletions) {
    const isNightly = NIGHTLY_TAG.test(entry.tag) || LEGACY_NIGHTLY_TAG.test(entry.tag);
    const current = releaseById(gh, repo, entry.id);
    if (
      !isNightly ||
      (current && (current.tag_name !== entry.tag || current.draft !== entry.draft))
    ) {
      outcome.skipped.push(entry);
      continue;
    }
    // A planned id that is gone touches nothing: its tag may now belong to a rebuilt release.
    if (current && applyDeletion(gh, repo, entry)) outcome.deleted.push(entry);
    else outcome.gone.push(entry);
  }
  return outcome;
}

// ---- Command line --------------------------------------------------------------------------------

function printPlan(plan) {
  const reasons = ["draft", "incomplete", "beyond-30", "legacy"];
  for (const reason of reasons) {
    const entries = plan.deletions.filter((entry) => entry.reason === reason);
    console.log(`\n${reason}: ${entries.length}`);
    for (const entry of entries) {
      console.log(
        `  ${entry.id}  ${entry.tag}${entry.deleteTag ? "  (+ tag)" : ""}  ${entry.detail}`,
      );
    }
  }
  console.log(`\nkept: ${plan.kept.length} (${plan.kept[0]} … ${plan.kept.at(-1)})`);
  console.log(
    `total to delete: ${plan.deletions.length} releases, ${plan.deletions.filter((entry) => entry.deleteTag).length} tags`,
  );
}

function cleanupCommand(repo, args) {
  if (args[0] === "--apply") {
    const plan = JSON.parse(readFileSync(args[1], "utf8"));
    const outcome = applyCleanup(ghCli, repo, plan);
    console.log(
      `deleted ${outcome.deleted.length}, already gone ${outcome.gone.length}, skipped ${outcome.skipped.length}`,
    );
    for (const entry of outcome.skipped)
      console.log(`  skipped ${entry.id} ${entry.tag}: changed since the review`);
    return;
  }
  const plan = cleanupPlan(listReleases(ghCli, repo));
  printPlan(plan);
  const file = args[0] ?? "nightly-cleanup-plan.json";
  writeFileSync(file, `${JSON.stringify(plan, null, 2)}\n`);
  console.log(
    `\nDry run: nothing deleted. Plan written to ${file}; apply it with: cleanup --apply ${file}`,
  );
}

function main([command, ...args]) {
  const repo = required("GITHUB_REPOSITORY");
  const env = (name) => process.env[name] ?? "";
  switch (command) {
    case "should-build": {
      const { build, reason } = shouldBuild(
        listReleases(ghCli, repo),
        required("GITHUB_SHA"),
        (tag) => tagCommit(ghCli, repo, tag),
      );
      console.log(reason);
      return output("build", String(build));
    }
    case "newest-nightly": {
      const { newest, reason } = newestNightly(listReleases(ghCli, repo), args[0]);
      console.log(reason);
      return output("newest", String(newest));
    }
    case "sweep-drafts":
      return console.log(
        sweepStaleDrafts(ghCli, repo).join("\n") || "No drafts left by earlier runs.",
      );
    case "check-tag": {
      const problem = nightlyTagProblem(required("RELEASE_TAG"), required("GITHUB_SHA"));
      if (problem) throw new Error(problem);
      return;
    }
    case "create-draft":
      return output(
        "release_id",
        createDraft(ghCli, {
          repo,
          tag: required("RELEASE_TAG"),
          sha: required("GITHUB_SHA"),
          name: env("RELEASE_NAME"),
          body: env("RELEASE_BODY"),
        }),
      );
    case "assert-draft":
      return assertDraft(ghCli, repo, args[0]);
    case "publish":
      return publishDraft(ghCli, {
        repo,
        id: args[0],
        name: env("RELEASE_NAME"),
        body: env("RELEASE_BODY"),
      });
    case "discard":
      return console.log(discardDraft(ghCli, repo, args[0]));
    case "retention": {
      const outcome = runRetention(ghCli, repo);
      if (outcome.refused) console.log(`::warning::${outcome.refused}`);
      return console.log(
        `Deleted ${outcome.deleted.length}: ${outcome.deleted.join(", ") || "none"}`,
      );
    }
    case "cleanup":
      return cleanupCommand(repo, args);
    default:
      throw new Error(`unknown command: ${command}`);
  }
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  try {
    main(process.argv.slice(2));
  } catch (error) {
    console.error(error.message);
    process.exit(1);
  }
}
