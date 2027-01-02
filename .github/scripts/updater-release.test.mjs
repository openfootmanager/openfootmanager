// @vitest-environment node
import { randomBytes } from "node:crypto";
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import {
  FEED_TAG,
  feedVersionProblem,
  baseVersionProblem,
  isMinisignPublicKey,
  latestStableVersion,
  nightlyVersion,
  promoteNightlyFeed,
  publishFeed,
  releaseOverlay,
  signingPlan,
  assertStableDraft,
  createStableDraft,
  stableDraftId,
  updaterFeed,
} from "./updater-release.mjs";
import { runReleaseScript } from "./releaseScriptFixture.mjs";

const REPO = "openfootmanager/openfootmanager";
const PLACEHOLDER =
  "PLACEHOLDER: replace with the public key printed by `npm run tauri signer generate` (#583, C1)";

const b64 = (text) => Buffer.from(text, "utf8").toString("base64");

/** A key number, as minisign writes it: 8 random bytes. */
const keyNumber = () => randomBytes(8);

/** `plugins.updater.pubkey` as `tauri signer generate` prints it: the .pub file, base64-encoded. */
function publicKey(keynum) {
  const key = Buffer.concat([Buffer.from("Ed"), keynum, randomBytes(32)]);
  const id = Buffer.from(keynum).reverse().toString("hex").toUpperCase();
  return b64(`untrusted comment: minisign public key: ${id}\n${key.toString("base64")}\n`);
}

/** A .sig file as the Tauri CLI writes it: the minisign signature box, base64-encoded. */
function signature(keynum, version, file = "Openfoot Manager Nightly.app.tar.gz") {
  const signed = Buffer.concat([Buffer.from("ED"), keynum, randomBytes(64)]);
  const trusted = `timestamp:1764990000\tfile:${file}${version === null ? "" : `\tversion:${version}`}`;
  return b64(
    `untrusted comment: signature from tauri secret key\n${signed.toString("base64")}\n` +
      `trusted comment: ${trusted}\n${randomBytes(64).toString("base64")}\n`,
  );
}

const NIGHTLY_VERSION = "0.3.0-nightly.412";
const NIGHTLY_TAG = "nightly-20261208-3290f25";

/** What a signed nightly's legs upload, with GitHub's names (spaces become dots). */
function nightlyAssets(version = NIGHTLY_VERSION) {
  const base = `Openfoot.Manager.Nightly_${version}`;
  const updaterFiles = [
    `${base}_aarch64.app.tar.gz`,
    `${base}_x64.app.tar.gz`,
    `${base}_amd64.AppImage`,
    `${base}_aarch64.AppImage`,
    `${base}_x64-setup.exe`,
  ];
  const others = [
    `${base}_aarch64.dmg`,
    `${base}_x64.dmg`,
    `${base}_amd64.deb`,
    `${base}_arm64.deb`,
    `Openfoot.Manager.Nightly-${version}-1.x86_64.rpm`,
    `Openfoot.Manager.Nightly-${version}-1.aarch64.rpm`,
  ];
  return { updaterFiles, others };
}

function signedRelease({ keynum, version = NIGHTLY_VERSION, sigVersion = version, extra = [] }) {
  const { updaterFiles, others } = nightlyAssets(version);
  const signatures = {};
  for (const name of [...updaterFiles, ...others.filter((n) => /deb$|rpm$/.test(n))]) {
    signatures[`${name}.sig`] = signature(keynum, sigVersion);
  }
  return {
    assetNames: [...updaterFiles, ...others, ...Object.keys(signatures), ...extra],
    signatures,
  };
}

function nightlyFeed(overrides = {}) {
  const keynum = overrides.keynum ?? keyNumber();
  const release = signedRelease({ keynum, ...overrides });
  return updaterFeed({
    channel: "nightly",
    repo: REPO,
    tag: NIGHTLY_TAG,
    version: NIGHTLY_VERSION,
    notes: "Rolling nightly build",
    pubDate: "2026-12-08T03:40:00Z",
    pubkey: overrides.pubkey ?? publicKey(keynum),
    ...release,
  });
}

describe("the nightly's app version", () => {
  /** Given the base version and this workflow's run number, when a nightly is built, then its version ranks by run. */
  it("is the base version, nightly, and the run number", () => {
    expect(nightlyVersion("0.3.0", "412")).toBe("0.3.0-nightly.412");
  });

  /** Given a base version that already carries a pre-release or build part, when a nightly is built, then it is refused. */
  it("refuses a base version that is not plain major.minor.patch", () => {
    expect(() => nightlyVersion("0.3.0-beta.1", "412")).toThrow(/0\.3\.0-beta\.1/);
    expect(() => nightlyVersion("0.3.0+abc", "412")).toThrow(/0\.3\.0\+abc/);
  });

  /** Given no run number, or one that is not a positive integer, when a nightly is built, then it is refused. */
  it("refuses a run number that is not a positive integer", () => {
    for (const run of ["", "0", "-3", "4.5", "12a", undefined]) {
      expect(() => nightlyVersion("0.3.0", run)).toThrow(/run number/);
    }
  });
});

describe("whether develop's base version may be built as a nightly, against a pre-release tag", () => {
  /** Given the newest stable release tagged with a pre-release suffix (v0.4.0-rc.1, published as stable), when develop's base is checked, then 0.4.0 is refused: its nightly, 0.4.0-nightly.<run>, ranks below 0.4.0-rc.1 ("nightly" sorts before "rc"). 0.4.1 is allowed, and 0.3.9 is refused. */
  it("refuses the base of a pre-release tag, whose nightly would rank below it", () => {
    expect(baseVersionProblem("0.4.0", "0.4.0-rc.1")).toMatch(/0\.4\.0-rc\.1/);
    expect(baseVersionProblem("0.4.1", "0.4.0-rc.1")).toBeNull();
    expect(baseVersionProblem("0.3.9", "0.4.0-rc.1")).toMatch(/0\.4\.0-rc\.1/);
  });
});

describe("whether develop's base version may be built as a nightly", () => {
  /** Given develop's base version above the newest stable release, or no stable release yet, when a nightly is about to be built, then it may be. */
  it("allows a base above the newest stable release", () => {
    expect(baseVersionProblem("0.3.0", "0.2.0")).toBeNull();
    expect(baseVersionProblem("0.3.0", null)).toBeNull();
    expect(baseVersionProblem("1.0.0", "0.9.9")).toBeNull();
  });

  /** Given versions whose parts pass 9, when they are compared, then they compare as numbers, not text. */
  it("compares each part as a number", () => {
    expect(baseVersionProblem("0.10.0", "0.9.0")).toBeNull();
    expect(baseVersionProblem("0.9.0", "0.10.0")).toMatch(/0\.10\.0/);
  });

  /** Given develop still at the version just released, or below it, when a nightly is about to be built, then it is refused, saying what to bump: its builds would rank below the release, and the switch to stable would move players to older code. */
  it("refuses a base that is not above the newest stable release", () => {
    for (const [base, stable] of [
      ["0.4.0", "0.4.0"],
      ["0.4.0", "0.4.1"],
      ["0.3.9", "0.4.0"],
    ]) {
      const problem = baseVersionProblem(base, stable);
      expect(problem).toMatch(
        new RegExp(`${base.replaceAll(".", "\\.")}.*${stable.replaceAll(".", "\\.")}`),
      );
      expect(problem).toMatch(/tauri\.conf\.json/);
    }
  });
});

describe("the newest stable release", () => {
  const published = (id, tag) => ({
    ...releaseWith({ id, tag, draft: false, assets: [] }),
    prerelease: false,
  });

  /** Given published stable releases, a hotfix of an older line published last, when the newest stable release is looked up, then it is the highest version, not the latest published. */
  it("is the highest published stable version", () => {
    const { gh } = fakeGh([published(1, "v0.2.0"), published(2, "v0.3.0"), published(3, "v0.2.1")]);

    expect(latestStableVersion(gh, REPO)).toBe("0.3.0");
  });

  /** Given v0.3.0 published and one higher release of a kind that is not a published stable release, when the newest stable release is looked up, then that one is left out: each kind on its own, so each exclusion is tested by itself. */
  it.each([
    ["a stable release's draft", { draft: true, prerelease: false, tag: "v0.4.0" }],
    ["a published pre-release", { draft: false, prerelease: true, tag: "v0.4.0" }],
    ["a nightly", { draft: false, prerelease: true, tag: "nightly-20261214-abc1234" }],
    ["the nightly feed", { draft: false, prerelease: true, tag: FEED_TAG }],
    ["a tag that is not a version", { draft: false, prerelease: false, tag: "v9-docs" }],
  ])("leaves out %s", (_kind, { draft, prerelease, tag }) => {
    const other = { ...releaseWith({ id: 4, tag, draft, assets: [] }), prerelease };
    const { gh } = fakeGh([published(2, "v0.3.0"), other]);

    expect(latestStableVersion(gh, REPO)).toBe("0.3.0");
  });

  /** Given a published stable tag with build metadata (v0.3.0+build.7), which check-release-state.sh and the app both accept as stable, when the newest stable release is looked up, then it counts, and develop at 0.3.0 is not above it. */
  it("counts a stable tag with build metadata", () => {
    const { gh } = fakeGh([published(1, "v0.2.0"), published(2, "v0.3.0+build.7")]);

    const newest = latestStableVersion(gh, REPO);

    expect(newest).toBe("0.3.0+build.7");
    expect(baseVersionProblem("0.3.0", newest)).toMatch(/0\.3\.0\+build\.7/);
    expect(baseVersionProblem("0.3.1", newest)).toBeNull();
  });

  /** Given no published stable release, when the newest is looked up, then there is none. */
  it("is none before the first stable release", () => {
    const { gh } = fakeGh([
      releaseWith({ id: 5, tag: "nightly-20261214-abc1234", draft: false, assets: [] }),
    ]);

    expect(latestStableVersion(gh, REPO)).toBeNull();
  });
});

describe("the nightly-version command the workflow runs", () => {
  const stable = (id, tag) => ({ id, tag_name: tag, draft: false, prerelease: false, assets: [] });
  const nightlyVersionAt = (version, releases) =>
    runReleaseScript("updater-release.mjs", ["nightly-version"], {
      releases,
      version,
      env: { GITHUB_RUN_NUMBER: "57" },
    });

  /** Given develop at 0.4.0 and v0.4.0 published, when prepare-nightly runs nightly-version, then it exits non-zero with the bump diagnostic and gives the workflow no app_version. */
  it("refuses a base the newest stable release has reached", () => {
    const run = nightlyVersionAt("0.4.0", [stable(1, "v0.3.0"), stable(2, "v0.4.0")]);

    expect(run.status).not.toBe(0);
    expect(run.stderr).toMatch(
      /develop's version 0\.4\.0 is not above the newest stable release, 0\.4\.0/,
    );
    expect(run.outputs).toEqual({});
  });

  /** Given develop at 0.4.0 and v0.4.0-rc.1 published as a stable release (prerelease flag off), when prepare-nightly runs nightly-version, then it refuses: 0.4.0-nightly.57 would rank below that release. */
  it("refuses a base whose nightly would rank below a published pre-release tag", () => {
    const run = nightlyVersionAt("0.4.0", [stable(1, "v0.3.0"), stable(2, "v0.4.0-rc.1")]);

    expect(run.status).not.toBe(0);
    expect(run.stderr).toMatch(/not above the newest stable release, 0\.4\.0-rc\.1/);
    expect(run.outputs).toEqual({});
  });

  /** Given develop at 0.4.0 and v0.3.0 the newest stable release, when nightly-version runs, then the workflow gets app_version 0.4.0-nightly.<run>. */
  it("gives a base above the newest stable release its nightly version", () => {
    const run = nightlyVersionAt("0.4.0", [stable(1, "v0.3.0")]);

    expect(run.status).toBe(0);
    expect(run.outputs).toEqual({ app_version: "0.4.0-nightly.57" });
  });
});

describe("whether a public key is real", () => {
  /** Given the key `tauri signer generate` prints, when it is checked, then it is a key. */
  it("accepts a minisign public key", () => {
    expect(isMinisignPublicKey(publicKey(keyNumber()))).toBe(true);
  });

  /** Given the placeholder in tauri.conf.json, or a truncated key, when it is checked, then it is not a key. */
  it("refuses the placeholder and a damaged key", () => {
    expect(isMinisignPublicKey(PLACEHOLDER)).toBe(false);
    expect(isMinisignPublicKey(publicKey(keyNumber()).slice(0, 60))).toBe(false);
    expect(isMinisignPublicKey("")).toBe(false);
  });
});

describe("the public key this repository ships", () => {
  /**
   * Given the tauri.conf.json committed on this branch
   * When its plugins.updater.pubkey is checked
   * Then it is a real minisign public key: a build carrying the placeholder ships no updater
   *      files and can never be updated, and the stable workflow refuses to build it (#583, C1).
   */
  it("is a real minisign public key, not the placeholder", () => {
    const config = JSON.parse(readFileSync("src-tauri/tauri.conf.json", "utf8"));

    expect(isMinisignPublicKey(config.plugins.updater.pubkey)).toBe(true);
  });
});

describe("whether a release is signed", () => {
  const real = publicKey(keyNumber());

  /** Given a stable release built with the placeholder key, when the workflow plans signing, then it refuses to ship it. */
  it("refuses a stable release with the placeholder public key", () => {
    expect(() =>
      signingPlan({ channel: "stable", pubkey: PLACEHOLDER, hasSigningKey: true }),
    ).toThrow(/placeholder/);
    expect(() =>
      signingPlan({ channel: "stable", pubkey: PLACEHOLDER, hasSigningKey: false }),
    ).toThrow(/placeholder/);
  });

  /** Given a stable release with a real public key but no private key, when signing is planned, then it is refused. */
  it("refuses a stable release without the private key", () => {
    expect(() => signingPlan({ channel: "stable", pubkey: real, hasSigningKey: false })).toThrow(
      /TAURI_SIGNING_PRIVATE_KEY/,
    );
  });

  /** Given a real public key and the private key, when signing is planned, then both channels sign. */
  it("signs either channel with a real public key and the private key", () => {
    for (const channel of ["stable", "nightly"]) {
      expect(signingPlan({ channel, pubkey: real, hasSigningKey: true })).toEqual({ sign: true });
    }
  });

  /** Given the placeholder and no private key, when a nightly is planned, then it ships unsigned, with a warning. */
  it("lets a nightly ship unsigned, with a warning, until the keypair exists", () => {
    const plan = signingPlan({ channel: "nightly", pubkey: PLACEHOLDER, hasSigningKey: false });
    expect(plan.sign).toBe(false);
    expect(plan.warning).toMatch(/placeholder/);
  });

  /** Given a private key but the placeholder public key, when a nightly is planned, then it is refused: the pair is half configured. */
  it("refuses a nightly with a private key and the placeholder public key", () => {
    expect(() =>
      signingPlan({ channel: "nightly", pubkey: PLACEHOLDER, hasSigningKey: true }),
    ).toThrow(/placeholder/);
  });

  /** Given a real public key and no private key, when a nightly is planned, then it is refused: the feed would go stale. */
  it("refuses a nightly with a real public key and no private key", () => {
    expect(() => signingPlan({ channel: "nightly", pubkey: real, hasSigningKey: false })).toThrow(
      /TAURI_SIGNING_PRIVATE_KEY/,
    );
  });

  /** Given an unknown channel, when signing is planned, then it is refused. */
  it("refuses an unknown channel", () => {
    expect(() => signingPlan({ channel: "beta", pubkey: real, hasSigningKey: true })).toThrow(
      /beta/,
    );
  });
});

describe("the build's config overlay", () => {
  /** Given a signed nightly, when its overlay is written, then it sets the run's version and turns on the updater files. */
  it("sets a signed nightly's version and updater files", () => {
    expect(releaseOverlay({ channel: "nightly", appVersion: NIGHTLY_VERSION, sign: true })).toEqual(
      { version: NIGHTLY_VERSION, bundle: { createUpdaterArtifacts: true } },
    );
  });

  /** Given an unsigned nightly, when its overlay is written, then it sets the version only. */
  it("sets only an unsigned nightly's version", () => {
    expect(
      releaseOverlay({ channel: "nightly", appVersion: NIGHTLY_VERSION, sign: false }),
    ).toEqual({ version: NIGHTLY_VERSION });
  });

  /** Given a stable release, when its overlay is written, then it keeps tauri.conf.json's version and turns on the updater files. */
  it("leaves a stable release's version alone", () => {
    expect(releaseOverlay({ channel: "stable", sign: true })).toEqual({
      bundle: { createUpdaterArtifacts: true },
    });
  });

  /** Given a nightly with no app version, when its overlay is written, then it is refused. */
  it("refuses a nightly without its version", () => {
    expect(() => releaseOverlay({ channel: "nightly", appVersion: "", sign: false })).toThrow(
      /APP_VERSION/,
    );
  });
});

describe("the feed a signed release publishes", () => {
  /** Given a signed nightly, when its feed is built, then every platform points at its updater file, with that file's signature. */
  it("lists every platform's updater file and signature", () => {
    const keynum = keyNumber();
    const release = signedRelease({ keynum });
    const feed = updaterFeed({
      channel: "nightly",
      repo: REPO,
      tag: NIGHTLY_TAG,
      version: NIGHTLY_VERSION,
      notes: "Rolling nightly build",
      pubDate: "2026-12-08T03:40:00Z",
      pubkey: publicKey(keynum),
      ...release,
    });

    const base = `https://github.com/${REPO}/releases/download/${NIGHTLY_TAG}/Openfoot.Manager.Nightly_${NIGHTLY_VERSION}`;
    expect(feed.version).toBe(NIGHTLY_VERSION);
    expect(feed.notes).toBe("Rolling nightly build");
    expect(feed.pub_date).toBe("2026-12-08T03:40:00Z");
    expect(Object.keys(feed.platforms).sort()).toEqual([
      "darwin-aarch64",
      "darwin-aarch64-app",
      "darwin-x86_64",
      "darwin-x86_64-app",
      "linux-aarch64",
      "linux-aarch64-appimage",
      "linux-x86_64",
      "linux-x86_64-appimage",
      "windows-x86_64",
      "windows-x86_64-nsis",
    ]);
    // Each platform, and its installer-specific key, serves its own file with that file's signature.
    const expected = [
      ["darwin-aarch64", "app", "_aarch64.app.tar.gz"],
      ["darwin-x86_64", "app", "_x64.app.tar.gz"],
      ["linux-x86_64", "appimage", "_amd64.AppImage"],
      ["linux-aarch64", "appimage", "_aarch64.AppImage"],
      ["windows-x86_64", "nsis", "_x64-setup.exe"],
    ];
    for (const [platform, installer, suffix] of expected) {
      const file = `Openfoot.Manager.Nightly_${NIGHTLY_VERSION}${suffix}`;
      const entry = { url: `${base}${suffix}`, signature: release.signatures[`${file}.sig`] };
      expect(feed.platforms[platform], platform).toEqual(entry);
      expect(feed.platforms[`${platform}-${installer}`], `${platform}-${installer}`).toEqual(entry);
    }
  });

  /** Given a deb or rpm install, when the feed is read, then it has no entry of its own: those get a notice, never an install (D1). */
  it("gives deb and rpm no entry of their own", () => {
    const keys = Object.keys(nightlyFeed().platforms);
    expect(keys.filter((key) => /deb|rpm/.test(key))).toEqual([]);
  });

  /** Given a stable release, which also ships the MSI, when its feed is built, then an MSI install updates from the MSI. */
  it("points an MSI install at the MSI on a stable release", () => {
    const keynum = keyNumber();
    const version = "0.4.0";
    const files = [
      "Openfoot.Manager_0.4.0_aarch64.app.tar.gz",
      "Openfoot.Manager_0.4.0_x64.app.tar.gz",
      "Openfoot.Manager_0.4.0_amd64.AppImage",
      "Openfoot.Manager_0.4.0_aarch64.AppImage",
      "Openfoot.Manager_0.4.0_x64-setup.exe",
      "Openfoot.Manager_0.4.0_x64_en-US.msi",
    ];
    const signatures = Object.fromEntries(
      files.map((name) => [`${name}.sig`, signature(keynum, version)]),
    );
    const feed = updaterFeed({
      channel: "stable",
      repo: REPO,
      tag: "v0.4.0",
      version,
      notes: "",
      pubDate: "2027-01-10T12:00:00Z",
      pubkey: publicKey(keynum),
      assetNames: [...files, ...Object.keys(signatures)],
      signatures,
    });

    expect(feed.platforms["windows-x86_64-msi"].url).toBe(
      `https://github.com/${REPO}/releases/download/v0.4.0/Openfoot.Manager_0.4.0_x64_en-US.msi`,
    );
    expect(feed.platforms["windows-x86_64"].url).toMatch(/_x64-setup\.exe$/);
  });

  /** Given a stable release missing its MSI, when its feed is built, then it is refused. */
  it("refuses a stable release without its MSI", () => {
    const keynum = keyNumber();
    const files = [
      "Openfoot.Manager_0.4.0_aarch64.app.tar.gz",
      "Openfoot.Manager_0.4.0_x64.app.tar.gz",
      "Openfoot.Manager_0.4.0_amd64.AppImage",
      "Openfoot.Manager_0.4.0_aarch64.AppImage",
      "Openfoot.Manager_0.4.0_x64-setup.exe",
    ];
    const signatures = Object.fromEntries(
      files.map((name) => [`${name}.sig`, signature(keynum, "0.4.0")]),
    );
    expect(() =>
      updaterFeed({
        channel: "stable",
        repo: REPO,
        tag: "v0.4.0",
        version: "0.4.0",
        notes: "",
        pubDate: "2027-01-10T12:00:00Z",
        pubkey: publicKey(keynum),
        assetNames: [...files, ...Object.keys(signatures)],
        signatures,
      }),
    ).toThrow(/windows-x86_64-msi/);
  });

  /** Given a release whose Windows leg uploaded no signature, when its feed is built, then it is refused and names the file. */
  it("refuses a platform whose updater file has no signature", () => {
    const keynum = keyNumber();
    const release = signedRelease({ keynum });
    const missing = `Openfoot.Manager.Nightly_${NIGHTLY_VERSION}_x64-setup.exe.sig`;
    delete release.signatures[missing];
    release.assetNames = release.assetNames.filter((name) => name !== missing);

    expect(() =>
      updaterFeed({
        channel: "nightly",
        repo: REPO,
        tag: NIGHTLY_TAG,
        version: NIGHTLY_VERSION,
        notes: "",
        pubDate: "2026-12-08T03:40:00Z",
        pubkey: publicKey(keynum),
        ...release,
      }),
    ).toThrow(/x64-setup\.exe\.sig/);
  });

  /** Given a release missing one platform's updater file, when its feed is built, then it is refused and names the platform. */
  it("refuses a release missing a platform", () => {
    const keynum = keyNumber();
    const release = signedRelease({ keynum });
    release.assetNames = release.assetNames.filter((name) => !name.includes("_aarch64.AppImage"));

    expect(() =>
      updaterFeed({
        channel: "nightly",
        repo: REPO,
        tag: NIGHTLY_TAG,
        version: NIGHTLY_VERSION,
        notes: "",
        pubDate: "2026-12-08T03:40:00Z",
        pubkey: publicKey(keynum),
        ...release,
      }),
    ).toThrow(/linux-aarch64/);
  });

  /** Given updater files signed by another key than tauri.conf.json's, when the feed is built, then it is refused: no build could install them. */
  it("refuses signatures made by another key", () => {
    expect(() => nightlyFeed({ pubkey: publicKey(keyNumber()) })).toThrow(/another key/);
  });

  /** Given the placeholder public key, when a feed is built, then it is refused. */
  it("refuses to build a feed against the placeholder", () => {
    expect(() => nightlyFeed({ pubkey: PLACEHOLDER })).toThrow(/placeholder/);
  });

  /** Given signatures made for another version than the feed announces, when the feed is built, then it is refused: requireSignedVersion would reject every one. */
  it("refuses signatures made for another version", () => {
    expect(() => nightlyFeed({ sigVersion: "0.3.0-nightly.411" })).toThrow(/0\.3\.0-nightly\.411/);
  });

  /** Given signatures with no version at all, when the feed is built, then it is refused. */
  it("refuses signatures that record no version", () => {
    expect(() => nightlyFeed({ sigVersion: null })).toThrow(/no version/);
  });

  /** Given a .sig asset whose content is not a signature (the asset's JSON metadata, say), when the feed is built, then it is refused, naming the file. */
  it("refuses a signature file that is not a minisign signature", () => {
    const keynum = keyNumber();
    const release = signedRelease({ keynum });
    const [sigName] = Object.keys(release.signatures);
    release.signatures[sigName] = JSON.stringify({ id: 1, name: sigName });

    expect(() =>
      updaterFeed({
        channel: "nightly",
        repo: REPO,
        tag: NIGHTLY_TAG,
        version: NIGHTLY_VERSION,
        notes: "",
        pubDate: "2026-12-08T03:40:00Z",
        pubkey: publicKey(keynum),
        ...release,
      }),
    ).toThrow(new RegExp(`${sigName.replaceAll(".", "\\.")} is not a minisign signature`));
  });

  /** Given two files that match one platform, when the feed is built, then it is refused rather than guessing. */
  it("refuses a platform with two candidate files", () => {
    const keynum = keyNumber();
    const stray = `Openfoot.Manager.Nightly_0.3.0-nightly.411_x64-setup.exe`;
    expect(() => nightlyFeed({ keynum, extra: [stray, `${stray}.sig`] })).toThrow(/more than one/);
  });
});

describe("whether the nightly feed may move to a version", () => {
  /** Given an empty feed, when the first signed nightly publishes, then it may. */
  it("lets the first nightly in", () => {
    expect(feedVersionProblem(null, "0.3.0-nightly.412")).toBeNull();
  });

  /** Given a feed holding something that is not a nightly version (written by hand), when a nightly publishes, then it replaces it. */
  it("replaces a feed that holds no nightly version", () => {
    expect(feedVersionProblem("0.3.0", "0.3.0-nightly.412")).toBeNull();
  });

  /** Given a version that is not a nightly's, when it is offered to the nightly feed, then it is refused. */
  it("refuses a version that is not a nightly's", () => {
    expect(feedVersionProblem("0.3.0-nightly.411", "0.3.0")).toMatch(/0\.3\.0 is not a nightly/);
  });

  /** Given a newer run, when it publishes, then the feed moves. */
  it("moves forward to a newer run", () => {
    expect(feedVersionProblem("0.3.0-nightly.411", "0.3.0-nightly.412")).toBeNull();
    expect(feedVersionProblem("0.3.0-nightly.99", "0.3.0-nightly.100")).toBeNull();
  });

  /** Given a new base version, when its first nightly publishes, then the feed moves even with a lower run. */
  it("moves forward to a higher base version", () => {
    expect(feedVersionProblem("0.3.0-nightly.900", "0.4.0-nightly.12")).toBeNull();
  });

  /** Given an older run finishing late (a re-run), when it publishes, then the feed stays: players would be offered nothing, or a downgrade. */
  it("refuses to move backwards or stay put", () => {
    expect(feedVersionProblem("0.3.0-nightly.412", "0.3.0-nightly.411")).toMatch(/411/);
    expect(feedVersionProblem("0.3.0-nightly.412", "0.3.0-nightly.412")).toMatch(/412/);
    expect(feedVersionProblem("0.4.0-nightly.1", "0.3.0-nightly.900")).toMatch(/0\.3\.0/);
  });
});

// ---- GitHub, through a faithful fake of `gh` --------------------------------------------------

/**
 * A fake `gh` over releases held in memory. It answers the calls the script makes the way the
 * REST API does: release by id or tag (404 when absent), asset download, delete and rename, release
 * create and asset upload to a release's upload_url. An asset's `state` is "uploaded" unless a
 * fixture says otherwise ("starter": an upload that never finished).
 *
 * `failUpload(name)` makes an upload of that name fail: "error" leaves nothing behind, "starter"
 * leaves an unfinished asset under the name, as a 502 mid-upload can.
 */
function fakeGh(releases, { failUpload = () => false, tags = {}, unreadableTags = [] } = {}) {
  const calls = [];
  let nextId = 9000;
  const notFound = () =>
    Object.assign(new Error("gh: Not Found (HTTP 404)"), { stderr: "HTTP 404" });
  const find = (id) => {
    const release = releases.find((candidate) => String(candidate.id) === String(id));
    if (!release) throw notFound();
    return release;
  };
  const stateOf = (found) => found.state ?? "uploaded";
  const nameTaken = (release, name, except) =>
    release.assets.some((candidate) => candidate.name === name && candidate !== except);
  // Without `Accept: application/octet-stream` the API returns the asset's metadata, not its bytes.
  const asset = ({ args, method }, [, id]) => {
    for (const release of releases) {
      const found = release.assets.find((candidate) => String(candidate.id) === id);
      if (!found) continue;
      if (method === "DELETE") {
        release.assets = release.assets.filter((candidate) => candidate !== found);
        return "";
      }
      if (method === "PATCH") {
        const { name } = fields(args);
        if (nameTaken(release, name, found)) throw new Error("HTTP 422 already_exists");
        found.name = name;
        return JSON.stringify({ id: found.id, name, state: stateOf(found) });
      }
      if (args.includes("Accept: application/octet-stream")) return found.content;
      return JSON.stringify({ id: found.id, name: found.name, state: stateOf(found) });
    }
    throw notFound();
  };
  const byTag = (_call, [, tag]) => {
    const release = releases.find((candidate) => candidate.tag_name === tag && !candidate.draft);
    if (!release) throw notFound();
    return JSON.stringify(release);
  };
  // gh sends Content-Length only for a file (`--input -` streams stdin with none), and the
  // upload host refuses a body without one.
  const upload = ({ args }, [, id, encodedName]) => {
    const release = find(id);
    const name = decodeURIComponent(encodedName);
    const source = args[args.indexOf("--input") + 1];
    if (!args.includes("--input") || source === "-") throw new Error("HTTP 411 Length Required");
    if (nameTaken(release, name)) throw new Error("HTTP 422 already_exists");
    const failure = failUpload(name);
    if (failure === "starter") {
      release.assets.push({ id: nextId++, name, content: "", state: "starter" });
    }
    if (failure) throw new Error("HTTP 502 Bad Gateway");
    const uploaded = { id: nextId++, name, content: readFileSync(source, "utf8") };
    release.assets.push(uploaded);
    return JSON.stringify({ ...uploaded, state: "uploaded" });
  };
  // A PATCH changes the fields it sends, as the API does; anything else reads the release.
  const byId = ({ args, method }, [, id]) => {
    const release = find(id);
    if (method === "PATCH") Object.assign(release, fields(args));
    return JSON.stringify(release);
  };
  // Fields as `gh api` sends them: `-f` a string, `-F` typed (true/false become booleans, digits a
  // number). The API rejects a field of the wrong type with a 422.
  const fields = (args) => {
    const body = {};
    for (const [index, flag] of args.entries()) {
      if (flag !== "-f" && flag !== "-F") continue;
      const [name, ...rest] = args[index + 1].split("=");
      const value = rest.join("=");
      if (flag === "-f") body[name] = value;
      else if (value === "true" || value === "false") body[name] = value === "true";
      else if (/^\d+$/.test(value)) body[name] = Number(value);
      else body[name] = value;
    }
    return body;
  };
  const SHAPE = {
    tag_name: "string",
    target_commitish: "string",
    name: "string",
    body: "string",
    draft: "boolean",
    prerelease: "boolean",
    make_latest: "string",
  };
  const create = ({ args, method }) => {
    if (method !== "POST") throw new Error(`unexpected gh ${args.join(" ")}`);
    const body = fields(args);
    for (const [name, value] of Object.entries(body)) {
      if (typeof value !== SHAPE[name]) {
        throw new Error(`HTTP 422: ${name} must be a ${SHAPE[name]}, got ${typeof value}`);
      }
    }
    const release = {
      id: nextId++,
      tag_name: body.tag_name,
      target_commitish: body.target_commitish,
      name: body.name,
      draft: body.draft ?? false,
      prerelease: body.prerelease ?? false,
      make_latest: body.make_latest,
      assets: [],
    };
    release.upload_url = `https://uploads.github.com/repos/${REPO}/releases/${release.id}/assets{?name,label}`;
    releases.push(release);
    return JSON.stringify(release);
  };
  // `--paginate --slurp` wraps each page in an outer array.
  const list = ({ args, method }) => {
    if (method !== "GET") throw new Error(`unexpected gh ${args.join(" ")}`);
    return JSON.stringify(args.includes("--slurp") ? [releases] : releases);
  };
  // A tag as the git API has it: a name pointing at a commit, or (annotated) at a tag object that
  // points at the commit. `tags` maps a name to its commit, or to { annotated, commit }.
  const tagRef = (_call, [, name]) => {
    if (unreadableTags.includes(name)) throw new Error("gh: Bad Gateway (HTTP 502)");
    const tag = tags[name];
    if (!tag) throw notFound();
    const object =
      typeof tag === "string" ? { sha: tag, type: "commit" } : { sha: tag.annotated, type: "tag" };
    return JSON.stringify({ ref: `refs/tags/${name}`, object });
  };
  const tagObject = (_call, [, sha]) => {
    const tag = Object.values(tags).find((candidate) => candidate.annotated === sha);
    if (!tag) throw notFound();
    return JSON.stringify({ sha, object: { sha: tag.commit, type: "commit" } });
  };
  const routes = [
    [/\/git\/ref\/tags\/(.+)$/, tagRef],
    [/\/git\/tags\/([0-9a-f]+)$/, tagObject],
    [/\/releases\?per_page=100$/, list],
    [/releases\/assets\/(\d+)$/, asset],
    [/releases\/tags\/(.+)$/, byTag],
    [/^https:\/\/uploads\.github\.com\/repos\/.+\/releases\/(\d+)\/assets\?name=(.+)$/, upload],
    [/releases\/(\d+)$/, byId],
    [/\/releases$/, create],
  ];
  const gh = (args, input) => {
    calls.push(args.join(" "));
    const method = args.includes("--method") ? args[args.indexOf("--method") + 1] : "GET";
    const path = args.find((arg) => /^(repos\/|https:)/.test(arg)) ?? "";
    for (const [pattern, answer] of routes) {
      const match = path.match(pattern);
      if (match) return answer({ args, input, method }, match);
    }
    throw new Error(`unexpected gh ${args.join(" ")}`);
  };
  return { gh, calls };
}

function releaseWith({ id, tag, draft, assets }) {
  return {
    id,
    tag_name: tag,
    draft,
    prerelease: true,
    upload_url: `https://uploads.github.com/repos/${REPO}/releases/${id}/assets{?name,label}`,
    assets,
  };
}

function draftWithSignatures(keynum, version = NIGHTLY_VERSION) {
  const release = signedRelease({ keynum, version });
  let assetId = 100;
  return releaseWith({
    id: 7,
    tag: NIGHTLY_TAG,
    draft: true,
    assets: release.assetNames.map((name) => ({
      id: assetId++,
      name,
      content: release.signatures[name] ?? "binary",
    })),
  });
}

const STABLE_VERSION = "0.4.0";

/** A stable release's draft as its legs leave it: every updater file, the MSI, and their signatures. */
function stableDraft(keynum) {
  const files = [
    "Openfoot.Manager_0.4.0_aarch64.app.tar.gz",
    "Openfoot.Manager_0.4.0_x64.app.tar.gz",
    "Openfoot.Manager_0.4.0_amd64.AppImage",
    "Openfoot.Manager_0.4.0_aarch64.AppImage",
    "Openfoot.Manager_0.4.0_x64-setup.exe",
    "Openfoot.Manager_0.4.0_x64_en-US.msi",
  ];
  let assetId = 300;
  const assets = files.flatMap((name) => [
    { id: assetId++, name, content: "binary" },
    { id: assetId++, name: `${name}.sig`, content: signature(keynum, STABLE_VERSION) },
  ]);
  return { ...releaseWith({ id: 70, tag: "v0.4.0", draft: true, assets }), prerelease: false };
}

describe("the one draft every stable leg uploads to", () => {
  const SHA = "1234567890abcdef1234567890abcdef12345678";

  /** Given no release for this version, when create-stable-draft runs before the matrix, then it makes one draft, not a pre-release, named and described for this version at the commit built, and every leg gets its id. */
  it("makes the one draft before any leg starts", () => {
    const { gh, calls } = fakeGh([
      releaseWith({ id: 40, tag: "v0.2.0", draft: false, assets: [] }),
    ]);

    const id = createStableDraft(gh, { repo: REPO, version: "0.3.0", sha: SHA });

    const posts = calls.filter((call) => call.includes("--method POST"));
    expect(posts).toHaveLength(1);
    expect(posts[0]).toContain("tag_name=v0.3.0");
    expect(posts[0]).toContain(`target_commitish=${SHA}`);
    expect(posts[0]).toContain("name=Openfoot Manager v0.3.0");
    expect(posts[0]).toContain("blob/v0.3.0/docs/BETA_TESTING_GUIDE.md");
    expect(posts[0]).toContain("draft=true");
    expect(posts[0]).toContain("prerelease=false");
    expect(stableDraftId(gh, REPO, "0.3.0")).toBe(id);
  });

  /** Given this version's draft from an earlier attempt at the same commit (all jobs re-run), when create-stable-draft runs, then every leg uploads to that draft and no second one is made. */
  it("reuses this version's draft from an earlier attempt", () => {
    const earlier = {
      ...releaseWith({ id: 42, tag: "v0.3.0", draft: true, assets: [] }),
      target_commitish: SHA,
    };
    const { gh, calls } = fakeGh([earlier]);

    expect(createStableDraft(gh, { repo: REPO, version: "0.3.0", sha: SHA })).toBe(42);
    expect(calls.filter((call) => /--method (POST|PATCH|DELETE)/.test(call))).toEqual([]);
  });

  /** Given this version's draft made for an older commit (release moved on, or a draft made by hand), when create-stable-draft runs, then the draft is pointed at the commit this run builds, so publishing tags v<version> there and not at the older commit. */
  it("points a reused draft at the commit this run builds", () => {
    const OLDER = "0000000000000000000000000000000000000001";
    const earlier = {
      ...releaseWith({ id: 42, tag: "v0.3.0", draft: true, assets: [] }),
      target_commitish: OLDER,
    };
    const { gh } = fakeGh([earlier]);

    expect(createStableDraft(gh, { repo: REPO, version: "0.3.0", sha: SHA })).toBe(42);
    expect(earlier.target_commitish).toBe(SHA);
  });

  /** Given this version already published, when create-stable-draft runs, then it refuses and makes nothing. */
  it("refuses a version already published", () => {
    const { gh, calls } = fakeGh([
      releaseWith({ id: 40, tag: "v0.3.0", draft: false, assets: [] }),
    ]);

    expect(() => createStableDraft(gh, { repo: REPO, version: "0.3.0", sha: SHA })).toThrow(
      /v0\.3\.0 is already published/,
    );
    expect(calls.filter((call) => call.includes("--method"))).toEqual([]);
  });

  /** Given two drafts for this version (the race this replaces), when create-stable-draft runs, then it refuses and makes nothing, rather than guess which one the legs should fill. */
  it("refuses a version with two drafts", () => {
    const { gh, calls } = fakeGh([
      releaseWith({ id: 41, tag: "v0.3.0", draft: true, assets: [] }),
      releaseWith({ id: 42, tag: "v0.3.0", draft: true, assets: [] }),
    ]);

    expect(() => createStableDraft(gh, { repo: REPO, version: "0.3.0", sha: SHA })).toThrow(
      /2 drafts for v0\.3\.0/,
    );
    expect(calls.filter((call) => call.includes("--method"))).toEqual([]);
  });
});

describe("the tag a stable draft will be published under", () => {
  const SHA = "1234567890abcdef1234567890abcdef12345678";
  const OLDER = "0000000000000000000000000000000000000001";
  const writes = (calls) => calls.filter((call) => /--method (POST|PATCH|DELETE)/.test(call));

  /** Given v0.3.0 already a git tag at an older commit and a draft for it, when a run at a newer commit reaches create-stable-draft, then it refuses and changes nothing: GitHub publishes under the tag as it stands, so the release would be the older commit whatever the draft says. */
  it("refuses a draft whose tag already exists at another commit", () => {
    const earlier = {
      ...releaseWith({ id: 42, tag: "v0.3.0", draft: true, assets: [] }),
      target_commitish: OLDER,
    };
    const { gh, calls } = fakeGh([earlier], { tags: { "v0.3.0": OLDER } });

    expect(() => createStableDraft(gh, { repo: REPO, version: "0.3.0", sha: SHA })).toThrow(
      /tag v0\.3\.0 already exists at 0000000000000000000000000000000000000001/,
    );
    expect(writes(calls)).toEqual([]);
  });

  /** Given v0.3.0 already a git tag at an older commit and no release for it, when create-stable-draft runs, then it makes no draft. */
  it("makes no draft when the tag already exists at another commit", () => {
    const { gh, calls } = fakeGh([], { tags: { "v0.3.0": OLDER } });

    expect(() => createStableDraft(gh, { repo: REPO, version: "0.3.0", sha: SHA })).toThrow(
      /tag v0\.3\.0 already exists/,
    );
    expect(writes(calls)).toEqual([]);
  });

  /** Given v0.3.0 an annotated tag whose commit is the one this run builds, when create-stable-draft runs, then it follows the tag object to that commit and makes the draft. */
  it("makes the draft when an annotated tag already points at this commit", () => {
    const { gh, calls } = fakeGh([], {
      tags: { "v0.3.0": { annotated: "abcdef0000000000000000000000000000000001", commit: SHA } },
    });

    createStableDraft(gh, { repo: REPO, version: "0.3.0", sha: SHA });

    expect(writes(calls)).toHaveLength(1);
  });

  /** Given the tag lookup failing with a server error, when create-stable-draft runs, then it refuses and changes nothing: an unreadable tag is not a missing one. */
  it("refuses when the tag cannot be checked", () => {
    const { gh, calls } = fakeGh([], { unreadableTags: ["v0.3.0"] });

    expect(() => createStableDraft(gh, { repo: REPO, version: "0.3.0", sha: SHA })).toThrow(
      /HTTP 502/,
    );
    expect(writes(calls)).toEqual([]);
  });
});

describe("the guard each stale retry runs into", () => {
  const SHA = "1234567890abcdef1234567890abcdef12345678";
  const LATER = "fedcba0987654321fedcba0987654321fedcba09";
  const draftFor = (target) => ({
    id: 42,
    tag_name: "v0.3.0",
    draft: true,
    prerelease: false,
    target_commitish: target,
    assets: [],
  });
  const run = (args, target) =>
    runReleaseScript("updater-release.mjs", args, {
      releases: [draftFor(target)],
      version: "0.3.0",
      env: { GITHUB_SHA: SHA },
    });
  const writes = (calls) =>
    calls.filter((call) =>
      ["POST", "PATCH", "DELETE"].includes(call[call.indexOf("--method") + 1]),
    );

  /** Given a later run that took the draft over, when an earlier run's leg is retried, then assert-stable-draft fails before the upload step and writes nothing. */
  it("stops a leg's retry at assert-stable-draft", () => {
    const retry = run(["assert-stable-draft", "42"], LATER);

    expect(retry.status).not.toBe(0);
    expect(retry.stderr).toMatch(/a later run took it over/);
    expect(writes(retry.calls)).toEqual([]);
  });

  /** Given a later run that took the draft over, when an earlier run's finalize is retried, then feed stable fails before it uploads the feed or publishes, and writes nothing. */
  it("stops a finalize retry at feed stable", () => {
    const retry = run(["feed", "stable"], LATER);

    expect(retry.status).not.toBe(0);
    expect(retry.stderr).toMatch(/a later run took it over/);
    expect(writes(retry.calls)).toEqual([]);
  });

  /** Given the draft still this run's, when a leg runs assert-stable-draft, then it passes. */
  it("lets a leg of the run that owns the draft through", () => {
    expect(run(["assert-stable-draft", "42"], SHA).status).toBe(0);
  });
});

describe("the create-stable-draft command the workflow runs", () => {
  const SHA = "1234567890abcdef1234567890abcdef12345678";
  const createAt = (releases) =>
    runReleaseScript("updater-release.mjs", ["create-stable-draft"], {
      releases,
      version: "0.3.0",
      env: { GITHUB_SHA: SHA },
    });

  /** Given no release for v0.3.0, when create-stable-draft runs, then it makes the draft and hands its id to the legs as release_id. */
  it("hands the legs the id of the draft it made", () => {
    const run = createAt([]);

    expect(run.status).toBe(0);
    const [draft] = run.releases;
    expect(draft).toMatchObject({ tag_name: "v0.3.0", draft: true, target_commitish: SHA });
    expect(run.outputs).toEqual({ release_id: String(draft.id) });
  });

  /** Given v0.3.0's draft left by an earlier run, when create-stable-draft runs again, then it hands the legs that draft's id and makes no second one. */
  it("hands the legs the id of the draft it reused", () => {
    const earlier = {
      id: 42,
      tag_name: "v0.3.0",
      draft: true,
      prerelease: false,
      target_commitish: SHA,
      assets: [],
    };

    const run = createAt([earlier]);

    expect(run.status).toBe(0);
    expect(run.releases).toHaveLength(1);
    expect(run.outputs).toEqual({ release_id: "42" });
  });
});

describe("a stable leg uploads only to its own run's draft", () => {
  const SHA = "1234567890abcdef1234567890abcdef12345678";
  const draftFor = (target, draft = true) => ({
    ...releaseWith({ id: 42, tag: "v0.3.0", draft, assets: [] }),
    target_commitish: target,
  });

  /** Given the draft made for this run's commit, when a leg checks it before uploading, then it may upload. */
  it("lets a leg upload to the draft for its commit", () => {
    const { gh } = fakeGh([draftFor(SHA)]);

    expect(() => assertStableDraft(gh, REPO, 42, SHA)).not.toThrow();
  });

  /** Given a later run that pointed the draft at its own commit, when a leg of the earlier run is retried, then it refuses: its installers would be published under a tag at the later commit. */
  it("refuses a draft a later run took over", () => {
    const { gh } = fakeGh([draftFor("fedcba0987654321fedcba0987654321fedcba09")]);

    expect(() => assertStableDraft(gh, REPO, 42, SHA)).toThrow(/later run/);
  });

  /** Given the draft already published, when a leg is retried, then it refuses to upload to it. */
  it("refuses a release already published", () => {
    const { gh } = fakeGh([draftFor(SHA, false)]);

    expect(() => assertStableDraft(gh, REPO, 42, SHA)).toThrow(/published/);
  });
});

describe("finding the stable release's draft", () => {
  /** Given this version's draft beside a published release and another version's draft, when finalize-stable looks for it, then it finds only that draft. */
  it("finds the one draft for this version", () => {
    const { gh } = fakeGh([
      releaseWith({ id: 40, tag: "v0.2.0", draft: false, assets: [] }),
      releaseWith({ id: 41, tag: "v0.2.1", draft: true, assets: [] }),
      releaseWith({ id: 42, tag: "v0.3.0", draft: true, assets: [] }),
    ]);

    expect(stableDraftId(gh, REPO, "0.3.0")).toBe(42);
  });

  /** Given no draft for this version, or two (a raced creation), when finalize-stable looks, then it refuses rather than guess. */
  it("refuses when there is not exactly one draft", () => {
    const none = fakeGh([releaseWith({ id: 40, tag: "v0.3.0", draft: false, assets: [] })]);
    const two = fakeGh([
      releaseWith({ id: 41, tag: "v0.3.0", draft: true, assets: [] }),
      releaseWith({ id: 42, tag: "v0.3.0", draft: true, assets: [] }),
    ]);

    expect(() => stableDraftId(none.gh, REPO, "0.3.0")).toThrow(/one draft for v0\.3\.0, found 0/);
    expect(() => stableDraftId(two.gh, REPO, "0.3.0")).toThrow(/found 2/);
  });

  /** Given finalize-stable re-run after it published the release with its feed (a lost response to `gh release edit`), when it looks for the draft, then there is nothing left to do. */
  it("finds nothing to do once the release is published with its feed", () => {
    const published = releaseWith({
      id: 40,
      tag: "v0.3.0",
      draft: false,
      assets: [{ id: 1, name: "latest.json", content: "{}" }],
    });
    const { gh, calls } = fakeGh([published]);

    expect(stableDraftId(gh, REPO, "0.3.0")).toBeNull();
    expect(calls.filter((call) => call.includes("--method"))).toEqual([]);
  });
});

describe("publishing the feed onto the release", () => {
  /** Given a signed nightly's draft, when the feed is published, then latest.json is attached to that draft. */
  it("attaches latest.json to the draft", () => {
    const keynum = keyNumber();
    const draft = draftWithSignatures(keynum);
    const { gh } = fakeGh([draft]);

    publishFeed(gh, {
      repo: REPO,
      channel: "nightly",
      id: 7,
      version: NIGHTLY_VERSION,
      notes: "Rolling nightly build",
      pubkey: publicKey(keynum),
      now: new Date("2026-12-08T03:40:00Z"),
    });

    const feed = JSON.parse(draft.assets.find((asset) => asset.name === "latest.json").content);
    expect(feed.version).toBe(NIGHTLY_VERSION);
    expect(feed.platforms["windows-x86_64"].url).toContain(`/download/${NIGHTLY_TAG}/`);
  });

  /** Given no notes from the workflow (the stable release), when the feed is published, then it carries the release's own notes. */
  it("takes the release's own notes when none are given", () => {
    const keynum = keyNumber();
    const draft = stableDraft(keynum);
    draft.body = "What this build brings";
    const { gh } = fakeGh([draft]);

    publishFeed(gh, {
      repo: REPO,
      channel: "stable",
      id: draft.id,
      version: STABLE_VERSION,
      notes: undefined,
      pubkey: publicKey(keynum),
      now: new Date("2026-12-08T03:40:00Z"),
    });

    const feed = JSON.parse(draft.assets.find((asset) => asset.name === "latest.json").content);
    expect(feed.notes).toBe("What this build brings");
  });

  /** Given notes from the workflow (the nightly) and a release body, when the feed is published, then the workflow's notes win. */
  it("prefers the notes it is given over the release's body", () => {
    const keynum = keyNumber();
    const draft = draftWithSignatures(keynum);
    draft.body = "The draft's placeholder body";
    const { gh } = fakeGh([draft]);

    publishFeed(gh, {
      repo: REPO,
      channel: "nightly",
      id: 7,
      version: NIGHTLY_VERSION,
      notes: "Rolling nightly build",
      pubkey: publicKey(keynum),
      now: new Date("2026-12-08T03:40:00Z"),
    });

    const feed = JSON.parse(draft.assets.find((asset) => asset.name === "latest.json").content);
    expect(feed.notes).toBe("Rolling nightly build");
  });

  /** Given a re-run whose draft already holds a latest.json, when the feed is published again, then the old one is replaced. */
  it("replaces an earlier latest.json on a re-run", () => {
    const keynum = keyNumber();
    const draft = draftWithSignatures(keynum);
    draft.assets.push({ id: 555, name: "latest.json", content: "{}" });
    const { gh } = fakeGh([draft]);

    publishFeed(gh, {
      repo: REPO,
      channel: "nightly",
      id: 7,
      version: NIGHTLY_VERSION,
      notes: "",
      pubkey: publicKey(keynum),
      now: new Date("2026-12-08T03:40:00Z"),
    });

    const feeds = draft.assets.filter((asset) => asset.name === "latest.json");
    expect(feeds).toHaveLength(1);
    expect(JSON.parse(feeds[0].content).version).toBe(NIGHTLY_VERSION);
  });

  /** Given a re-run whose draft holds a copy staged by the first run (an earlier pub_date), when the feed is published again, then the new feed goes live, not the stale copy. */
  it("uploads afresh over a staged copy that differs", () => {
    const keynum = keyNumber();
    const draft = draftWithSignatures(keynum);
    const stale = JSON.stringify({ version: NIGHTLY_VERSION, pub_date: "2026-12-07T03:40:00Z" });
    draft.assets.push({ id: 556, name: `latest.json.${NIGHTLY_VERSION}`, content: stale });
    const { gh } = fakeGh([draft]);

    publishFeed(gh, {
      repo: REPO,
      channel: "nightly",
      id: 7,
      version: NIGHTLY_VERSION,
      notes: "",
      pubkey: publicKey(keynum),
      now: new Date("2026-12-08T03:40:00Z"),
    });

    const feeds = draft.assets.filter((asset) => asset.name.startsWith("latest.json"));
    expect(feeds.map((asset) => asset.name)).toEqual(["latest.json"]);
    expect(JSON.parse(feeds[0].content).pub_date).toBe("2026-12-08T03:40:00.000Z");
  });

  /**
   * Given the placeholder public key (signingPlan built this nightly unsigned)
   * When the feed is published
   * Then nothing is attached or uploaded, and the step says why.
   */
  it("publishes no feed for an unsigned nightly", () => {
    const draft = releaseWith({ id: 7, tag: NIGHTLY_TAG, draft: true, assets: [] });
    const { gh, calls } = fakeGh([draft]);

    const outcome = publishFeed(gh, {
      repo: REPO,
      channel: "nightly",
      id: 7,
      version: NIGHTLY_VERSION,
      notes: "",
      pubkey: PLACEHOLDER,
    });

    expect(outcome).toMatch(/unsigned/);
    expect(draft.assets).toEqual([]);
    expect(calls).toEqual([]);
  });

  /** Given the placeholder public key, when a stable release's feed is published, then it is refused. */
  it("refuses a stable feed against the placeholder", () => {
    const draft = releaseWith({ id: 7, tag: "v0.4.0", draft: true, assets: [] });
    const { gh } = fakeGh([draft]);

    expect(() =>
      publishFeed(gh, {
        repo: REPO,
        channel: "stable",
        id: 7,
        version: "0.4.0",
        notes: "",
        pubkey: PLACEHOLDER,
      }),
    ).toThrow(/placeholder/);
  });

  /** Given a release that is already published, when the feed is published, then it is refused: the feed goes on before publishing. */
  it("refuses a release that is no longer a draft", () => {
    const keynum = keyNumber();
    const draft = draftWithSignatures(keynum);
    draft.draft = false;
    const { gh } = fakeGh([draft]);

    expect(() =>
      publishFeed(gh, {
        repo: REPO,
        channel: "nightly",
        id: 7,
        version: NIGHTLY_VERSION,
        notes: "",
        pubkey: publicKey(keynum),
      }),
    ).toThrow(/not a draft/);
  });

  /** Given finalize re-run after it published the release with its feed, when the feed step runs again, then it leaves the published feed alone so the rest of finalize can finish. */
  it("leaves a published release's feed alone on a re-run", () => {
    const keynum = keyNumber();
    const release = draftWithSignatures(keynum);
    release.draft = false;
    release.assets.push({ id: 500, name: "latest.json", content: "published feed" });
    const { gh, calls } = fakeGh([release]);

    const message = publishFeed(gh, {
      repo: REPO,
      channel: "nightly",
      id: 7,
      version: NIGHTLY_VERSION,
      notes: "",
      pubkey: publicKey(keynum),
    });

    expect(message).toMatch(/already published/);
    expect(calls.filter((call) => call.includes("--method"))).toEqual([]);
    expect(release.assets.find((asset) => asset.name === "latest.json").content).toBe(
      "published feed",
    );
  });
});

describe("moving the nightly feed to a published nightly", () => {
  const feedOf = (version) => JSON.stringify({ version, notes: "", pub_date: "", platforms: {} });

  /** Given no nightly-feed release yet, when the first signed nightly is promoted, then the feed release is made, a prerelease never marked latest, holding its latest.json. */
  it("creates the feed release on the first signed nightly", () => {
    const published = releaseWith({
      id: 7,
      tag: NIGHTLY_TAG,
      draft: false,
      assets: [{ id: 1, name: "latest.json", content: feedOf(NIGHTLY_VERSION) }],
    });
    const releases = [published];
    const { gh } = fakeGh(releases);

    const outcome = promoteNightlyFeed(gh, { repo: REPO, id: 7, sha: "3290f2564abc" });

    const feed = releases.find((release) => release.tag_name === FEED_TAG);
    expect(feed.prerelease).toBe(true);
    expect(feed.draft).toBe(false);
    expect(feed.make_latest).toBe("false");
    expect(feed.target_commitish).toBe("3290f2564abc");
    expect(JSON.parse(feed.assets.find((a) => a.name === "latest.json").content).version).toBe(
      NIGHTLY_VERSION,
    );
    expect(outcome).toMatch(NIGHTLY_VERSION);
  });

  /** Given a feed at an older run, when a newer nightly is promoted, then its latest.json replaces the feed's. */
  it("moves the feed forward", () => {
    const releases = [
      releaseWith({
        id: 7,
        tag: NIGHTLY_TAG,
        draft: false,
        assets: [{ id: 1, name: "latest.json", content: feedOf(NIGHTLY_VERSION) }],
      }),
      releaseWith({
        id: 3,
        tag: FEED_TAG,
        draft: false,
        assets: [{ id: 2, name: "latest.json", content: feedOf("0.3.0-nightly.411") }],
      }),
    ];
    const { gh } = fakeGh(releases);

    promoteNightlyFeed(gh, { repo: REPO, id: 7, sha: "3290f2564abc" });

    expect(releases[1].assets.map((a) => a.name)).toEqual(["latest.json"]);
    expect(JSON.parse(releases[1].assets[0].content).version).toBe(NIGHTLY_VERSION);
  });

  /** The nightly at NIGHTLY_VERSION (id 7), and a feed release (id 3) holding `feedAssets`. */
  const nightlyAndFeed = (feedAssets) => [
    releaseWith({
      id: 7,
      tag: NIGHTLY_TAG,
      draft: false,
      assets: [{ id: 1, name: "latest.json", content: feedOf(NIGHTLY_VERSION) }],
    }),
    releaseWith({ id: 3, tag: FEED_TAG, draft: false, assets: feedAssets }),
  ];

  /** Given the new feed fails to upload, when the nightly is promoted, then installed nightlies keep the old feed and the step fails. */
  it("keeps the old feed when the new one fails to upload", () => {
    const releases = nightlyAndFeed([
      { id: 2, name: "latest.json", content: feedOf("0.3.0-nightly.411") },
    ]);
    const { gh } = fakeGh(releases, { failUpload: () => "error" });

    expect(() => promoteNightlyFeed(gh, { repo: REPO, id: 7, sha: "3290f2564abc" })).toThrow(/502/);
    const live = releases[1].assets.find((a) => a.name === "latest.json");
    expect(JSON.parse(live.content).version).toBe("0.3.0-nightly.411");
  });

  /** Given an upload that never finished (a "starter" asset, under the staged name or the live one), when the nightly is promoted again, then it is cleared and the feed moves. */
  it("clears an upload that never finished, then moves the feed", () => {
    for (const leftover of [`latest.json.${NIGHTLY_VERSION}`, "latest.json"]) {
      const releases = nightlyAndFeed([{ id: 2, name: leftover, content: "", state: "starter" }]);
      const { gh } = fakeGh(releases);

      promoteNightlyFeed(gh, { repo: REPO, id: 7, sha: "3290f2564abc" });

      expect(
        releases[1].assets.map((a) => a.name),
        leftover,
      ).toEqual(["latest.json"]);
      expect(JSON.parse(releases[1].assets[0].content).version).toBe(NIGHTLY_VERSION);
    }
  });

  /** Given a move that uploaded the new feed but stopped before it replaced the live one, when an older nightly is promoted, then it is refused: the feed's highest version is still on the release. */
  it("will not go back after a move that stopped part-way", () => {
    const staged = {
      id: 2,
      name: "latest.json.0.3.0-nightly.413",
      content: feedOf("0.3.0-nightly.413"),
    };
    const releases = nightlyAndFeed([staged]);
    const { gh } = fakeGh(releases);

    expect(() => promoteNightlyFeed(gh, { repo: REPO, id: 7, sha: "3290f2564abc" })).toThrow(
      /0\.3\.0-nightly\.413/,
    );
    expect(releases[1].assets).toEqual([staged]);
  });

  /** Given a stale staged copy from an older move beside the live feed, when a newer nightly is promoted, then only the new latest.json is left. */
  it("clears older staged copies once the feed has moved", () => {
    const releases = nightlyAndFeed([
      { id: 2, name: "latest.json", content: feedOf("0.3.0-nightly.411") },
      { id: 4, name: "latest.json.0.3.0-nightly.410", content: feedOf("0.3.0-nightly.410") },
    ]);
    const { gh } = fakeGh(releases);

    promoteNightlyFeed(gh, { repo: REPO, id: 7, sha: "3290f2564abc" });

    expect(releases[1].assets.map((a) => a.name)).toEqual(["latest.json"]);
    expect(JSON.parse(releases[1].assets[0].content).version).toBe(NIGHTLY_VERSION);
  });

  /** Given that same part-way move, when its own nightly is promoted again, then the staged feed goes live without a second upload. */
  it("finishes a move that stopped part-way", () => {
    const releases = nightlyAndFeed([
      {
        id: 2,
        name: `latest.json.${NIGHTLY_VERSION}`,
        content: feedOf(NIGHTLY_VERSION),
      },
    ]);
    const { gh, calls } = fakeGh(releases);

    promoteNightlyFeed(gh, { repo: REPO, id: 7, sha: "3290f2564abc" });

    expect(releases[1].assets.map((a) => a.name)).toEqual(["latest.json"]);
    expect(JSON.parse(releases[1].assets[0].content).version).toBe(NIGHTLY_VERSION);
    expect(calls.some((call) => call.includes("uploads.github.com"))).toBe(false);
  });

  /** Given a feed already at a newer run, when an older nightly is promoted (a late re-run), then the feed is left alone and the step fails. */
  it("refuses to move the feed backwards", () => {
    const releases = [
      releaseWith({
        id: 7,
        tag: NIGHTLY_TAG,
        draft: false,
        assets: [{ id: 1, name: "latest.json", content: feedOf("0.3.0-nightly.411") }],
      }),
      releaseWith({
        id: 3,
        tag: FEED_TAG,
        draft: false,
        assets: [{ id: 2, name: "latest.json", content: feedOf(NIGHTLY_VERSION) }],
      }),
    ];
    const { gh } = fakeGh(releases);

    expect(() => promoteNightlyFeed(gh, { repo: REPO, id: 7, sha: "3290f2564abc" })).toThrow(/411/);
    expect(JSON.parse(releases[1].assets[0].content).version).toBe(NIGHTLY_VERSION);
  });

  /** Given finalize re-run after the feed already moved to this nightly, when it is promoted again, then nothing changes and the step succeeds. */
  it("leaves the feed alone when it already offers this nightly", () => {
    const releases = [
      releaseWith({
        id: 7,
        tag: NIGHTLY_TAG,
        draft: false,
        assets: [{ id: 1, name: "latest.json", content: feedOf(NIGHTLY_VERSION) }],
      }),
      releaseWith({
        id: 3,
        tag: FEED_TAG,
        draft: false,
        assets: [{ id: 2, name: "latest.json", content: feedOf(NIGHTLY_VERSION) }],
      }),
    ];
    const { gh, calls } = fakeGh(releases);

    const outcome = promoteNightlyFeed(gh, { repo: REPO, id: 7, sha: "3290f2564abc" });

    expect(outcome).toMatch(/already offers/);
    expect(calls.filter((call) => call.includes("--method"))).toEqual([]);
  });

  /** Given an unsigned nightly (no latest.json), when it is promoted, then the feed is not touched and the step says why. */
  it("leaves the feed alone for an unsigned nightly", () => {
    const releases = [releaseWith({ id: 7, tag: NIGHTLY_TAG, draft: false, assets: [] })];
    const { gh, calls } = fakeGh(releases);

    const outcome = promoteNightlyFeed(gh, { repo: REPO, id: 7, sha: "3290f2564abc" });

    expect(outcome).toMatch(/unsigned/);
    expect(releases).toHaveLength(1);
    expect(calls.some((call) => call.includes("--method POST"))).toBe(false);
  });

  /** Given a nightly still a draft, when it is promoted, then it is refused: the feed's links would not resolve yet. */
  it("refuses a nightly that is not published", () => {
    const releases = [
      releaseWith({
        id: 7,
        tag: NIGHTLY_TAG,
        draft: true,
        assets: [{ id: 1, name: "latest.json", content: feedOf(NIGHTLY_VERSION) }],
      }),
    ];
    const { gh } = fakeGh(releases);

    expect(() => promoteNightlyFeed(gh, { repo: REPO, id: 7, sha: "3290f2564abc" })).toThrow(
      /not published/,
    );
  });
});
