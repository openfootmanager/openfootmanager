#!/usr/bin/env node
// The updater's side of a release (#583, slice C): the version a nightly is built as, whether a
// build is signed, and the feed (`latest.json`) an installed build reads to find its update.
//
//   node .github/scripts/updater-release.mjs nightly-version          (GITHUB_RUN_NUMBER)
//   node .github/scripts/updater-release.mjs prepare <channel>        (HAS_SIGNING_KEY, APP_VERSION for a nightly)
//   node .github/scripts/updater-release.mjs feed nightly <release id>  (APP_VERSION, RELEASE_BODY)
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

import { execFileSync } from "node:child_process";
import { appendFileSync, readFileSync, writeFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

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
 * problem, unless each platform has exactly one updater file, signed by the committed key for
 * exactly the version announced. That is what an installed build would check, so a feed that
 * passes here is one every build can install from.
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

const isNotFound = (error) => /HTTP 404/.test(`${error.stderr ?? ""}${error.message ?? ""}`);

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

/** Put `content` on the release as `name`, replacing an earlier upload (a re-run's). */
function replaceAsset(gh, repo, release, name, content) {
  for (const old of release.assets.filter((asset) => asset.name === name)) {
    gh(["api", "--method", "DELETE", `repos/${repo}/releases/assets/${old.id}`]);
  }
  const uploadUrl = release.upload_url.replace(/\{.*\}$/, "");
  gh(
    [
      "api",
      "--method",
      "POST",
      `${uploadUrl}?name=${encodeURIComponent(name)}`,
      "-H",
      "Content-Type: application/json",
      "--input",
      "-",
    ],
    content,
  );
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
  // A re-run of finalize-nightly after it published (stable stops earlier, in stableDraftId): the
  // feed went on with the release, so the steps after this one (which are idempotent) can finish.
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
  replaceAsset(gh, repo, release, FEED_FILE, feedText(feed));
  return `Attached ${FEED_FILE} for ${version} to ${release.tag_name} (${Object.keys(feed.platforms).length} entries).`;
}

/** The fixed release nightly builds read, made on the first signed nightly. Never "latest". */
function feedRelease(gh, repo, sha) {
  const existing = releaseByTag(gh, repo, FEED_TAG);
  if (existing) return existing;
  return JSON.parse(
    gh([
      "api",
      "--method",
      "POST",
      `repos/${repo}/releases`,
      "-f",
      `tag_name=${FEED_TAG}`,
      "-f",
      `target_commitish=${sha}`,
      "-f",
      "name=Nightly update feed",
      "-f",
      "body=The feed installed nightly builds read to find their update. Each published nightly replaces latest.json here; the installers stay on the nightly's own release.",
      "-F",
      "draft=false",
      "-F",
      "prerelease=true",
      "-f",
      "make_latest=false",
    ]),
  );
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
  const current = feed.assets.find((asset) => asset.name === FEED_FILE);
  const currentVersion = current ? JSON.parse(downloadAsset(gh, repo, current.id)).version : null;
  // A re-run of finalize after this nightly was already promoted.
  if (currentVersion === next) return `The nightly feed already offers ${next}; leaving it.`;
  const problem = feedVersionProblem(currentVersion, next);
  if (problem) throw new Error(problem);
  replaceAsset(gh, repo, feed, FEED_FILE, content);
  return `The nightly feed now offers ${next} (${nightly.tag_name}).`;
}

// ---- Command line ------------------------------------------------------------------------------

function ghCli(args, input) {
  return execFileSync("gh", args, {
    encoding: "utf8",
    input,
    maxBuffer: 64 * 1024 * 1024,
  });
}

function output(name, value) {
  if (process.env.GITHUB_OUTPUT) appendFileSync(process.env.GITHUB_OUTPUT, `${name}=${value}\n`);
  console.log(`${name}=${value}`);
}

function required(name) {
  const value = process.env[name];
  if (!value) throw new Error(`${name} is required`);
  return value;
}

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

/**
 * The one draft for this stable version; tauri-action (with a tag) is what made it. A re-run after
 * publishing finds none and stops here: the stable release's feed is attached before it is
 * published, so there is nothing left to do.
 */
export function stableDraftId(gh, repo, version) {
  const tag = `v${version}`;
  const releases = JSON.parse(
    gh(["api", "--paginate", "--slurp", `repos/${repo}/releases?per_page=100`]),
  ).flat();
  const drafts = releases.filter((release) => release.draft && release.tag_name === tag);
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
  return publishFeed(ghCli, {
    repo,
    channel,
    id: stableDraftId(ghCli, repo, version),
    version,
    notes,
    pubkey,
  });
}

function main([command, ...args]) {
  switch (command) {
    case "nightly-version":
      return output(
        "app_version",
        nightlyVersion(committedConfig().version, process.env.GITHUB_RUN_NUMBER),
      );
    case "prepare":
      return prepare(args[0]);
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
