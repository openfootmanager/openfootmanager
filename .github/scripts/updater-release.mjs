#!/usr/bin/env node
// The updater's side of a release (#583, slice C): the version a nightly is built as, whether a
// build is signed, and the feed (`latest.json`) an installed build reads to find its update.
//
//   node .github/scripts/updater-release.mjs nightly-version          (GITHUB_RUN_NUMBER, GITHUB_REPOSITORY, GH_TOKEN)
//   node .github/scripts/updater-release.mjs prepare <channel>        (HAS_SIGNING_KEY, APP_VERSION for a nightly)
//   node .github/scripts/updater-release.mjs create-stable-draft      (GITHUB_REPOSITORY, GITHUB_SHA, GH_TOKEN)
//   node .github/scripts/updater-release.mjs feed nightly <release id>  (APP_VERSION, RELEASE_BODY)
//   node .github/scripts/updater-release.mjs assert-stable-draft <release id>  (GITHUB_SHA)
//   node .github/scripts/updater-release.mjs feed stable               (RELEASE_BODY)
//   node .github/scripts/updater-release.mjs promote-nightly-feed <release id>  (GITHUB_SHA)
//
// `feed` and `promote-nightly-feed` need GITHUB_REPOSITORY and an authenticated `gh` (GH_TOKEN).
// Outputs for the workflow go to $GITHUB_OUTPUT.
//
// Why the feed is built here and not by tauri-action: tauri-action's uploadUpdaterJson has every
// matrix leg download latest.json, merge its own platforms in and upload it again (v1.0.0
// src/upload-version-json.ts), so two legs finishing together drop each other's platforms, the
// same race that once gave one tag two drafts. Built once, from the signatures the legs uploaded,
// it is complete or the release is not published.

import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { api, ghCli, isNotFound, output, required } from "./gh.mjs";

/** The fixed release a nightly build reads its updates from (the nightly overlay's endpoint). */
export const FEED_TAG = "nightly-feed";

/** Written by `prepare`, passed to tauri-action as `--config` after the committed configs. */
export const OVERLAY_PATH = "src-tauri/tauri.release.conf.json";

const FEED_FILE = "latest.json";
const CONFIG_PATH = "src-tauri/tauri.conf.json";
const CHANNELS = ["stable", "nightly"];

// ---- Versions ----------------------------------------------------------------------------------

/**
 * A nightly's app version: `<base>-nightly.<run>`. Semver ranks the numeric run, so each run's
 * build is newer than the one before and below the stable release of the same base. The run is
 * the workflow's run number, which GitHub counts per workflow file: renaming
 * nightly-tauri-action.yml would restart it, and the nightly feed would then refuse every build
 * until the count passed the old one (feedVersionProblem).
 */
export function nightlyVersion(baseVersion, runNumber) {
  if (!/^\d+\.\d+\.\d+$/.test(baseVersion ?? "")) {
    throw new Error(
      `${CONFIG_PATH}'s version ${baseVersion} must be plain major.minor.patch; the nightly adds -nightly.<run>`,
    );
  }
  const run = String(runNumber ?? "");
  if (!/^[1-9]\d*$/.test(run)) {
    throw new Error(`the run number "${run}" must be a positive integer (GITHUB_RUN_NUMBER)`);
  }
  return `${baseVersion}-nightly.${run}`;
}

/**
 * A version's rank, with or without a leading `v`, as `[major, minor, patch, isRelease]`, or null
 * when it is not a version. Build metadata does not count (semver 2.0.0 §10), and a pre-release
 * ranks below its release (§11). Two pre-releases of one version rank alike here, which only
 * matters for picking the newest release: a nightly's base must clear the numbers alone
 * (baseVersionProblem).
 */
function versionRank(version) {
  const parts = /^v?(\d+)\.(\d+)\.(\d+)(-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$/.exec(
    version ?? "",
  );
  return parts ? [...parts.slice(1, 4).map(Number), parts[4] ? 0 : 1] : null;
}

/** Negative, zero or positive as `a` ranks below, with or above `b`, part by part. */
function compareParts(a, b) {
  for (const [index, part] of a.entries()) {
    if (part !== b[index]) return part - b[index];
  }
  return 0;
}

/**
 * Why a nightly may not be built from `baseVersion` when `latestStable` is the newest published
 * stable release, or null if it may (#1570). A nightly is `<base>-nightly.<run>`, which semver
 * ranks below `<base>`: built from a base not above the newest release, every nightly ranks
 * below code older than its own, and the switch to stable (channel_switch::may_switch_to) would
 * move its players to that older code, where their careers may not open.
 */
export function baseVersionProblem(baseVersion, latestStable) {
  const stable = versionRank(latestStable);
  const base = versionRank(baseVersion);
  // The numbers alone, not semver: against a stable tag with a pre-release suffix (v0.4.0-rc.1),
  // base 0.4.0 ranks above it, yet its nightly 0.4.0-nightly.<run> ranks below it ("nightly"
  // sorts before "rc"). Only a higher major.minor.patch keeps every nightly above.
  if (!stable || !base || compareParts(base.slice(0, 3), stable.slice(0, 3)) > 0) return null;
  return (
    `develop's version ${baseVersion} is not above the newest stable release, ${latestStable}. ` +
    `Bump the version in ${CONFIG_PATH}, and the same version in src-tauri/Cargo.toml and ` +
    `package.json, above ${latestStable} before the next nightly.`
  );
}

/**
 * The newest published stable release's version, by semver, or null if there is none. The
 * highest, not the most recently published: a hotfix of an older line can be published last.
 * Drafts, pre-releases (the nightlies and their feed) and tags that are not a version are left out.
 */
export function latestStableVersion(gh, repo) {
  const releases = JSON.parse(
    gh(["api", "--paginate", "--slurp", `repos/${repo}/releases?per_page=100`]),
  ).flat();
  const versions = releases
    .filter((release) => !release.draft && !release.prerelease)
    .map((release) => ({
      version: release.tag_name.replace(/^v/, ""),
      rank: versionRank(release.tag_name),
    }))
    .filter(({ rank }) => rank !== null)
    .sort((a, b) => compareParts(a.rank, b.rank));
  return versions.length > 0 ? versions.at(-1).version : null;
}

function nightlyParts(version) {
  const parts = /^(\d+)\.(\d+)\.(\d+)-nightly\.(\d+)$/.exec(version ?? "");
  return parts ? parts.slice(1).map(Number) : null;
}

/**
 * Why the nightly feed may not move from `current` to `next`, or null if it may. Only forward: a
 * re-run of an older nightly that finishes late must not offer players an older build.
 */
export function feedVersionProblem(current, next) {
  if (current === null || current === undefined) return null;
  const to = nightlyParts(next);
  if (!to) return `${next} is not a nightly version`;
  const from = nightlyParts(current);
  // A feed holding something that is not a nightly version (written by hand) is replaced.
  if (!from) return null;
  for (const [index, part] of to.entries()) {
    if (part > from[index]) return null;
    if (part < from[index]) break;
  }
  return `the nightly feed is at ${current} and ${next} is not newer, so the feed stays where it is`;
}

// ---- Keys and signatures (minisign, as the Tauri CLI writes them) ------------------------------

/** Base64 text decoded, or null when it is not base64 at all. */
function decodedText(value) {
  const trimmed = String(value ?? "").trim();
  if (!/^[A-Za-z0-9+/]+={0,2}$/.test(trimmed)) return null;
  return Buffer.from(trimmed, "base64").toString("utf8");
}

/**
 * The key number of `plugins.updater.pubkey`, or null when it is not a minisign public key. The
 * config holds the .pub file base64-encoded: a comment line, then base64 of "Ed", the 8-byte key
 * number and the 32-byte Ed25519 key.
 */
function publicKeyNumber(pubkey) {
  const lines = decodedText(pubkey)?.split("\n") ?? [];
  if (!lines[0]?.startsWith("untrusted comment:")) return null;
  const key = Buffer.from(lines[1] ?? "", "base64");
  if (key.length !== 42 || key.subarray(0, 2).toString("latin1") !== "Ed") return null;
  return key.subarray(2, 10).toString("hex");
}

/** Whether `pubkey` is a real public key rather than the placeholder (or a damaged key). */
export function isMinisignPublicKey(pubkey) {
  return publicKeyNumber(pubkey) !== null;
}

/**
 * A .sig file's key number and the version its trusted comment records (null when it records
 * none), or null when it is not a minisign signature. The file is the signature box
 * base64-encoded: a comment, base64 of the algorithm, the 8-byte key number and the 64-byte
 * signature, then `trusted comment: timestamp:…\tfile:…\tversion:…` and the global signature.
 */
function readSignature(sigFile) {
  const lines = decodedText(sigFile)?.split("\n") ?? [];
  const signature = Buffer.from(lines[1] ?? "", "base64");
  const trusted = lines[2] ?? "";
  if (signature.length !== 74 || !trusted.startsWith("trusted comment: ")) return null;
  const fields = trusted.slice("trusted comment: ".length).split("\t");
  const version = fields.find((field) => field.startsWith("version:"));
  return {
    keyNumber: signature.subarray(2, 10).toString("hex"),
    version: version ? version.slice("version:".length) : null,
  };
}

// ---- Signing -----------------------------------------------------------------------------------

/**
 * Whether this build signs its updater files, from the committed public key and whether the
 * private key is set. A stable release is always signed, so the placeholder never ships in one.
 * A nightly may ship unsigned only while the whole keypair is missing; half a pair is a mistake
 * either way. So "a nightly was signed" is the same as "the committed key is real", which is how
 * `feed` knows, in a job that cannot see the secret.
 */
export function signingPlan({ channel, pubkey, hasSigningKey }) {
  if (!CHANNELS.includes(channel)) throw new Error(`unknown channel ${channel}`);
  const realKey = isMinisignPublicKey(pubkey);
  if (channel === "stable") {
    if (!realKey) {
      throw new Error(
        `plugins.updater.pubkey in ${CONFIG_PATH} is still the placeholder: a stable release must be signed, so commit the public key from \`npm run tauri signer generate\` first (#583, C1).`,
      );
    }
    if (!hasSigningKey) {
      throw new Error(
        "A stable release must be signed, but TAURI_SIGNING_PRIVATE_KEY is not set in the release environment.",
      );
    }
    return { sign: true };
  }
  if (realKey && hasSigningKey) return { sign: true };
  if (!realKey && !hasSigningKey) {
    return {
      sign: false,
      warning: `plugins.updater.pubkey is still the placeholder, so this nightly ships without updater files and the nightly feed stays where it is (#583, C1).`,
    };
  }
  if (!realKey) {
    throw new Error(
      `TAURI_SIGNING_PRIVATE_KEY is set, but plugins.updater.pubkey in ${CONFIG_PATH} is still the placeholder: commit the public half of the keypair.`,
    );
  }
  throw new Error(
    "plugins.updater.pubkey is a real key, but TAURI_SIGNING_PRIVATE_KEY is not set: an unsigned nightly would leave the nightly feed behind.",
  );
}

/** The config overlay a build is made with: a nightly's version, and the updater files when signed. */
export function releaseOverlay({ channel, appVersion, sign }) {
  const overlay = {};
  if (channel === "nightly") {
    if (!appVersion) throw new Error("APP_VERSION is required for a nightly");
    overlay.version = appVersion;
  }
  // Only here, never in tauri.conf.json: `tauri build` refuses to bundle with it on and no key.
  if (sign) overlay.bundle = { createUpdaterArtifacts: true };
  return overlay;
}

// ---- The feed ----------------------------------------------------------------------------------

/**
 * One entry per updater file, keyed as the updater plugin looks them up: `{os}-{arch}-{installer}`
 * first, then `{os}-{arch}`. deb and rpm installs get no entry of their own; they fall back to the
 * generic key, and slice D shows them a notice with a download link instead of installing (D1).
 */
const TARGETS = [
  { platform: "darwin-aarch64", installer: "app", file: /_aarch64\.app\.tar\.gz$/ },
  { platform: "darwin-x86_64", installer: "app", file: /_x64\.app\.tar\.gz$/ },
  { platform: "linux-x86_64", installer: "appimage", file: /_amd64\.AppImage$/ },
  { platform: "linux-aarch64", installer: "appimage", file: /_aarch64\.AppImage$/ },
  { platform: "windows-x86_64", installer: "nsis", file: /_x64-setup\.exe$/ },
];

/** Stable also ships the MSI (the MSI bundler refuses a nightly's pre-release version). */
const STABLE_ONLY = [
  { platform: "windows-x86_64", installer: "msi", file: /_x64_[^/]+\.msi$/, specificOnly: true },
];

const targetsFor = (channel) => (channel === "stable" ? [...TARGETS, ...STABLE_ONLY] : TARGETS);

/** Why one target cannot be served, or its file and signature. */
function targetEntry(target, { assetNames, signatures, keyNumber, version }) {
  const candidates = assetNames.filter((name) => target.file.test(name));
  if (candidates.length === 0) return { problem: `no file matching ${target.file.source}` };
  if (candidates.length > 1) return { problem: `more than one file: ${candidates.join(", ")}` };
  const [file] = candidates;
  const sigName = `${file}.sig`;
  const sigFile = assetNames.includes(sigName) ? signatures[sigName] : undefined;
  if (!sigFile) return { problem: `${sigName} is missing` };
  const signature = readSignature(sigFile);
  if (!signature) return { problem: `${sigName} is not a minisign signature` };
  if (signature.keyNumber !== keyNumber) {
    return { problem: `${sigName} was signed by another key than plugins.updater.pubkey` };
  }
  if (signature.version === null) {
    return { problem: `${sigName} records no version, which requireSignedVersion rejects` };
  }
  if (signature.version !== version) {
    return { problem: `${sigName} was signed for ${signature.version}, not ${version}` };
  }
  return { file, signature: String(sigFile).trim() };
}

/**
 * The feed for a release: each platform's updater file and its signature. Refuses, naming every
 * problem, unless each platform has exactly one updater file whose `.sig` is well formed, names
 * the committed key's number, and records exactly the version announced. It reads the signatures'
 * metadata only: no signature is verified against the installer's bytes, nor against the key.
 * The installed updater does that before it installs, so a bad signature that passes here is
 * refused there, never installed.
 */
export function updaterFeed({
  channel,
  repo,
  tag,
  version,
  notes,
  pubDate,
  pubkey,
  assetNames,
  signatures,
}) {
  const keyNumber = publicKeyNumber(pubkey);
  if (!keyNumber) {
    throw new Error(
      "plugins.updater.pubkey is the placeholder, not a public key: no feed can be built against it",
    );
  }
  const platforms = {};
  const problems = [];
  for (const target of targetsFor(channel)) {
    const specific = `${target.platform}-${target.installer}`;
    const entry = targetEntry(target, { assetNames, signatures, keyNumber, version });
    if (entry.problem) {
      problems.push(`${target.specificOnly ? specific : target.platform}: ${entry.problem}`);
      continue;
    }
    const served = {
      url: `https://github.com/${repo}/releases/download/${tag}/${encodeURIComponent(entry.file)}`,
      signature: entry.signature,
    };
    platforms[specific] = served;
    if (!target.specificOnly) platforms[target.platform] = served;
  }
  if (problems.length > 0) {
    throw new Error(
      `The ${channel} feed for ${tag} cannot be built:\n  - ${problems.join("\n  - ")}`,
    );
  }
  return { version, notes, pub_date: pubDate, platforms };
}

// ---- GitHub, through gh ------------------------------------------------------------------------

// Throws on a 404, unlike nightly-releases.mjs's: every id given here is one this run made.
function releaseById(gh, repo, id) {
  return JSON.parse(gh(["api", `repos/${repo}/releases/${id}`]));
}

function releaseByTag(gh, repo, tag) {
  try {
    return JSON.parse(gh(["api", `repos/${repo}/releases/tags/${tag}`]));
  } catch (error) {
    if (isNotFound(error)) return null;
    throw error;
  }
}

function downloadAsset(gh, repo, assetId) {
  return gh([
    "api",
    "-H",
    "Accept: application/octet-stream",
    `repos/${repo}/releases/assets/${assetId}`,
  ]);
}

function deleteAsset(gh, repo, asset) {
  gh(["api", "--method", "DELETE", `repos/${repo}/releases/assets/${asset.id}`]);
}

/** Upload from a file: gh sets Content-Length only for a file, and the upload host needs one. */
function uploadAsset(gh, release, name, content) {
  const directory = mkdtempSync(join(tmpdir(), "ofm-feed-"));
  const file = join(directory, "upload.json");
  try {
    writeFileSync(file, content);
    const uploadUrl = release.upload_url.replace(/\{.*\}$/, "");
    return JSON.parse(
      gh([
        "api",
        "--method",
        "POST",
        `${uploadUrl}?name=${encodeURIComponent(name)}`,
        "-H",
        "Content-Type: application/json",
        "--input",
        file,
      ]),
    );
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
}

// latest.json, and the copies a move stages beside it as latest.json.<version>.
const isFeedAsset = (asset) => asset.name === FEED_FILE || asset.name.startsWith(`${FEED_FILE}.`);
// "starter" is an upload that never finished: it has a name and no usable content.
const isUploaded = (asset) => (asset.state ?? "uploaded") === "uploaded";
const stagedName = (version) => `${FEED_FILE}.${version}`;

/**
 * Make `content` the release's latest.json for `version`. A release cannot hold two assets of one
 * name, so the new feed is uploaded beside the old one as latest.json.<version>, and only then
 * does the old one go and the staged copy take its name. A failure at any step leaves either the
 * old feed serving, or (after the delete) only the new one staged, with no feed served until the
 * next attempt finishes the rename; promoteNightlyFeed's rank check still counts the staged copy.
 * Uploads that never finished are cleared first; an identical staged copy is
 * reused rather than uploaded again.
 */
function replaceFeed(gh, repo, release, version, content) {
  const staged = stagedName(version);
  for (const unfinished of release.assets.filter((a) => isFeedAsset(a) && !isUploaded(a))) {
    deleteAsset(gh, repo, unfinished);
  }
  const feedAssets = release.assets.filter((a) => isFeedAsset(a) && isUploaded(a));
  let ready = feedAssets.find((asset) => asset.name === staged);
  if (ready && downloadAsset(gh, repo, ready.id) !== content) {
    deleteAsset(gh, repo, ready);
    ready = undefined;
  }
  ready ??= uploadAsset(gh, release, staged, content);
  for (const live of feedAssets.filter((asset) => asset.name === FEED_FILE)) {
    deleteAsset(gh, repo, live);
  }
  api(gh, "PATCH", `repos/${repo}/releases/assets/${ready.id}`, { name: FEED_FILE });
  for (const older of feedAssets.filter((a) => a.name !== FEED_FILE && a.name !== staged)) {
    deleteAsset(gh, repo, older);
  }
}

const feedText = (feed) => `${JSON.stringify(feed, null, 2)}\n`;

/**
 * Build the release's feed from the signatures its legs uploaded and attach it, while the release
 * is still a draft, so it is published together with the files it points at.
 */
export function publishFeed(gh, { repo, channel, id, version, notes, pubkey, now = new Date() }) {
  if (!isMinisignPublicKey(pubkey)) {
    if (channel === "nightly") {
      return "This nightly is unsigned (plugins.updater.pubkey is the placeholder), so it publishes no feed.";
    }
    throw new Error(
      "plugins.updater.pubkey is the placeholder: a stable release must carry a feed.",
    );
  }
  const release = releaseById(gh, repo, id);
  // A re-run of finalize-nightly after it published (stable never gets here: stableDraftId finds
  // no draft and `feed stable` stops): the feed went on with the release, so the steps after this
  // one (which are idempotent) can finish.
  if (!release.draft && release.assets.some((asset) => asset.name === FEED_FILE)) {
    return `${release.tag_name} is already published with its ${FEED_FILE}; leaving it.`;
  }
  if (!release.draft) {
    throw new Error(
      `Release ${id} (${release.tag_name}) is not a draft: the feed goes on before it is published.`,
    );
  }
  const signatures = {};
  for (const asset of release.assets) {
    if (asset.name.endsWith(".sig")) signatures[asset.name] = downloadAsset(gh, repo, asset.id);
  }
  const feed = updaterFeed({
    channel,
    repo,
    tag: release.tag_name,
    version,
    // The stable release's notes are the release's own body; a nightly passes its body in.
    notes: notes ?? release.body ?? "",
    pubDate: now.toISOString(),
    pubkey,
    assetNames: release.assets.map((asset) => asset.name),
    signatures,
  });
  replaceFeed(gh, repo, release, version, feedText(feed));
  return `Attached ${FEED_FILE} for ${version} to ${release.tag_name} (${Object.keys(feed.platforms).length} entries).`;
}

/** The fixed release nightly builds read, made on the first signed nightly. Never "latest". */
function feedRelease(gh, repo, sha) {
  const existing = releaseByTag(gh, repo, FEED_TAG);
  if (existing) return existing;
  return api(gh, "POST", `repos/${repo}/releases`, {
    tag_name: FEED_TAG,
    target_commitish: sha,
    name: "Nightly update feed",
    body: "The feed installed nightly builds read to find their update. Each published nightly replaces latest.json here; the installers stay on the nightly's own release.",
    draft: false,
    prerelease: true,
    // A string in the API's schema ("true", "false" or "legacy"), not a boolean.
    make_latest: "false",
  });
}

/** Copy a published nightly's latest.json to the nightly feed, only ever forward. */
export function promoteNightlyFeed(gh, { repo, id, sha }) {
  const nightly = releaseById(gh, repo, id);
  if (nightly.draft) {
    throw new Error(
      `${nightly.tag_name} is not published: the feed would point at files nobody can download yet.`,
    );
  }
  const ownFeed = nightly.assets.find((asset) => asset.name === FEED_FILE);
  if (!ownFeed)
    return `${nightly.tag_name} is unsigned (no ${FEED_FILE}), so the nightly feed is left alone.`;
  const content = downloadAsset(gh, repo, ownFeed.id);
  const next = JSON.parse(content).version;
  const feed = feedRelease(gh, repo, sha);
  const offered = feed.assets.filter((asset) => isFeedAsset(asset) && isUploaded(asset));
  const live = offered.find((asset) => asset.name === FEED_FILE);
  const liveVersion = live ? JSON.parse(downloadAsset(gh, repo, live.id)).version : null;
  // A re-run of finalize after this nightly was already promoted.
  if (liveVersion === next) return `The nightly feed already offers ${next}; leaving it.`;
  const highest = highestOffered(offered.map((a) => (a === live ? liveVersion : stagedVersion(a))));
  // Equal to the highest: a move of this very nightly stopped part-way, and this finishes it.
  if (highest !== next) {
    const problem = feedVersionProblem(highest, next);
    if (problem) throw new Error(problem);
  }
  replaceFeed(gh, repo, feed, next, content);
  return `The nightly feed now offers ${next} (${nightly.tag_name}).`;
}

const stagedVersion = (asset) => asset.name.slice(FEED_FILE.length + 1);

/**
 * The highest version the feed has offered: the live latest.json's, or one a move staged before it
 * stopped. Kept on the release this way, the floor survives a move that deleted the live feed and
 * never renamed the new one, so a later run of an older nightly still cannot take the feed back.
 */
function highestOffered(versions) {
  let highest = null;
  for (const version of versions) {
    if (feedVersionProblem(highest, version) === null) highest = version;
  }
  return highest;
}

// ---- Command line ------------------------------------------------------------------------------

const committedConfig = () => JSON.parse(readFileSync(CONFIG_PATH, "utf8"));
const committedPubkey = () => committedConfig().plugins?.updater?.pubkey ?? "";

function prepare(channel) {
  const plan = signingPlan({
    channel,
    pubkey: committedPubkey(),
    hasSigningKey: process.env.HAS_SIGNING_KEY === "true",
  });
  if (plan.warning) console.log(`::warning::${plan.warning}`);
  const overlay = releaseOverlay({ channel, appVersion: process.env.APP_VERSION, sign: plan.sign });
  writeFileSync(OVERLAY_PATH, `${JSON.stringify(overlay, null, 2)}\n`);
  console.log(`Wrote ${OVERLAY_PATH}: ${JSON.stringify(overlay)}`);
}

/** Every release, drafts included, carrying `tag`. A tag name can belong to more than one. */
function releasesTagged(gh, repo, tag) {
  return JSON.parse(gh(["api", "--paginate", "--slurp", `repos/${repo}/releases?per_page=100`]))
    .flat()
    .filter((release) => release.tag_name === tag);
}

/**
 * The one draft every stable leg uploads to, made before the matrix starts (#1551); returns its
 * id. Each leg making its own (tauri-action does, given a tagName) let two legs that started
 * together leave two drafts for one version, which finalize-stable refuses. A re-run reuses this
 * version's draft, pointed at this run's commit. A published version, or two drafts, is a
 * person's to sort out.
 */
/**
 * The commit tag `tag` points at, following an annotated tag to its commit, or null when there is
 * no such tag. Only a 404 means no tag: any other failure throws, since a tag that could not be
 * read may still exist. (nightly-releases.mjs's tagCommit answers null to every failure, which
 * suits its build-or-not choice but would wave a stable release through here.)
 */
function tagCommit(gh, repo, tag) {
  let object;
  try {
    object = api(gh, "GET", `repos/${repo}/git/ref/tags/${tag}`).object;
  } catch (error) {
    if (isNotFound(error)) return null;
    throw error;
  }
  while (object.type === "tag") {
    object = api(gh, "GET", `repos/${repo}/git/tags/${object.sha}`).object;
  }
  return object.sha;
}

export function createStableDraft(gh, { repo, version, sha }) {
  const tag = `v${version}`;
  const tagged = releasesTagged(gh, repo, tag);
  if (tagged.some((release) => !release.draft)) {
    throw new Error(`${tag} is already published; bump the version to release again`);
  }
  if (tagged.length > 1) {
    throw new Error(
      `${tagged.length} drafts for ${tag}; delete all but the one to publish, then re-run`,
    );
  }
  // Publishing uses an existing tag as it stands, so a tag at another commit would put that
  // commit's release under this run's installers. Refused, and the tag never moved here: which
  // commit v<version> names is a person's decision.
  const tagAt = tagCommit(gh, repo, tag);
  if (tagAt !== null && tagAt !== sha) {
    throw new Error(
      `the tag ${tag} already exists at ${tagAt}, not this run's ${sha}: publishing would release that commit. Delete the tag, or run the release from that commit.`,
    );
  }
  const [earlier] = tagged;
  if (earlier) {
    // A draft has no tag yet: publishing creates it at target_commitish, which must be this
    // run's commit, not the one an earlier attempt (or a person) made the draft for.
    if (earlier.target_commitish !== sha) {
      api(gh, "PATCH", `repos/${repo}/releases/${earlier.id}`, { target_commitish: sha });
    }
    return earlier.id;
  }
  return api(gh, "POST", `repos/${repo}/releases`, {
    tag_name: tag,
    target_commitish: sha,
    name: `Openfoot Manager ${tag}`,
    body: `Download the installer for your platform below. For feedback and bug reports, please refer to the [Beta Testing Guide](https://github.com/${repo}/blob/${tag}/docs/BETA_TESTING_GUIDE.md).`,
    draft: true,
    // Not a pre-release, or GitHub has no release to badge as "Latest" and the page falls back
    // to tag-name ordering.
    prerelease: false,
  }).id;
}

/**
 * Refuse unless release `id` is still a draft for this run's commit (#1551). A later run reuses
 * the draft and points it at its own commit (createStableDraft); a retried leg or finalize of the
 * earlier run would otherwise put the earlier build on a release tagged at the later commit.
 */
export function assertStableDraft(gh, repo, id, sha) {
  const release = api(gh, "GET", `repos/${repo}/releases/${id}`);
  if (!release.draft) {
    throw new Error(`${release.tag_name} is already published; refusing to change it`);
  }
  if (release.target_commitish !== sha) {
    throw new Error(
      `${release.tag_name}'s draft is for ${release.target_commitish}, not this run's ${sha}: a later run took it over. Re-run that run instead.`,
    );
  }
}

/**
 * The one draft for this stable version; create-stable-draft (createStableDraft) is what made it.
 * Null when there is none because the release is already published with its feed: a re-run of
 * finalize after `gh release edit` published it but lost the response, with nothing left to do.
 * A published release without its feed is refused; it needs a person.
 */
export function stableDraftId(gh, repo, version) {
  const tag = `v${version}`;
  const tagged = releasesTagged(gh, repo, tag);
  const drafts = tagged.filter((release) => release.draft);
  const published = tagged.find((release) => !release.draft);
  const publishedWithFeed = published?.assets?.some((asset) => asset.name === FEED_FILE);
  if (drafts.length === 0 && publishedWithFeed) return null;
  if (drafts.length !== 1) throw new Error(`expected one draft for ${tag}, found ${drafts.length}`);
  return drafts[0].id;
}

function feed(repo, [channel, id]) {
  const pubkey = committedPubkey();
  // A nightly passes its body in; a stable feed takes the release's own (publishFeed).
  const notes = process.env.RELEASE_BODY || undefined;
  if (channel === "nightly") {
    if (!id) throw new Error("feed nightly needs the draft's release id");
    return publishFeed(ghCli, {
      repo,
      channel,
      id,
      version: required("APP_VERSION"),
      notes,
      pubkey,
    });
  }
  if (channel !== "stable") throw new Error(`unknown channel ${channel}`);
  const version = committedConfig().version;
  const draftId = stableDraftId(ghCli, repo, version);
  if (draftId === null)
    return `v${version} is already published with its ${FEED_FILE}; leaving it.`;
  // Checked here too: finalize publishes the draft after this step, at its target commit.
  assertStableDraft(ghCli, repo, draftId, required("GITHUB_SHA"));
  return publishFeed(ghCli, {
    repo,
    channel,
    id: draftId,
    version,
    notes,
    pubkey,
  });
}

function main([command, ...args]) {
  switch (command) {
    case "nightly-version": {
      const base = committedConfig().version;
      const problem = baseVersionProblem(
        base,
        latestStableVersion(ghCli, required("GITHUB_REPOSITORY")),
      );
      if (problem) throw new Error(problem);
      return output("app_version", nightlyVersion(base, process.env.GITHUB_RUN_NUMBER));
    }
    case "prepare":
      return prepare(args[0]);
    case "create-stable-draft": {
      const id = createStableDraft(ghCli, {
        repo: required("GITHUB_REPOSITORY"),
        version: committedConfig().version,
        sha: required("GITHUB_SHA"),
      });
      return output("release_id", String(id));
    }
    case "assert-stable-draft":
      return assertStableDraft(
        ghCli,
        required("GITHUB_REPOSITORY"),
        args[0],
        required("GITHUB_SHA"),
      );
    case "feed":
      return console.log(feed(required("GITHUB_REPOSITORY"), args));
    case "promote-nightly-feed":
      return console.log(
        promoteNightlyFeed(ghCli, {
          repo: required("GITHUB_REPOSITORY"),
          id: args[0],
          sha: required("GITHUB_SHA"),
        }),
      );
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
