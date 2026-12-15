// @vitest-environment node
import { describe, expect, it } from "vitest";
import { KEEP } from "./update-nightly-history.mjs";
import { runReleaseScript } from "./releaseScriptFixture.mjs";
import {
  applyCleanup,
  assertDraft,
  checkAssets,
  cleanupPlan,
  createDraft,
  discardDraft,
  MAX_AUTOMATIC_DELETIONS,
  newestNightly,
  missingPlatforms,
  nightlyTagProblem,
  publishDraft,
  retentionPlan,
  runRetention,
  shouldBuild,
  sweepStaleDrafts,
} from "./nightly-releases.mjs";

const REPO = "openfootmanager/openfootmanager";

// The installers of nightly-20261201-e128a84, a nightly every platform finished.
const COMPLETE = [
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
  "nightly-checksums.txt",
  "nightly-release-manifest.json",
];
const WINDOWS = COMPLETE.filter((name) => name.endsWith(".exe") || name.endsWith(".msi"));
// What a macOS and Linux leg left on one of the 30 Nov race's two drafts.
const MAC_AND_LINUX = COMPLETE.filter((name) => !WINDOWS.includes(name));

let nextId = 1000;

/** A release as `gh api repos/:repo/releases` lists it. */
function release({ tag, draft = false, day = 1, hour = 3, assets = COMPLETE, id = nextId++ }) {
  const at = `2026-11-${String(day).padStart(2, "0")}T${String(hour).padStart(2, "0")}:00:00Z`;
  return {
    id,
    tag_name: tag,
    draft,
    prerelease: true,
    created_at: at,
    published_at: draft ? null : at,
    assets: assets.map((name) => ({ name })),
  };
}

/** `count` complete published nightlies, newest first, one a day ending on 30 Nov. */
function publishedNightlies(count) {
  return Array.from({ length: count }, (_, index) =>
    release({
      tag: `nightly-2026${String(1130 - index).padStart(4, "0")}-${(0xabc0000 + index).toString(16)}`,
      day: 30,
      hour: 23 - (index % 24),
    }),
  ).map((entry, index) => ({
    ...entry,
    published_at: new Date(Date.UTC(2026, 10, 30, 23) - index * 86_400_000).toISOString(),
  }));
}

/**
 * A fake `gh` backed by a list of releases: it answers the calls the module makes and records
 * every one. Deleting a release removes it, so a second lookup sees 404 as GitHub would.
 */
function fakeGh(releases, { tags = [], vanished = [], unreadableTags = [] } = {}) {
  const state = {
    releases: releases.map((entry) => ({ ...entry })),
    tags: new Set(tags),
    calls: [],
  };
  const notFound = () =>
    Object.assign(new Error("gh: Not Found (HTTP 404)"), { stderr: "gh: Not Found (HTTP 404)" });
  const gh = (args) => {
    state.calls.push(args.join(" "));
    const [command, ...rest] = args;
    if (command !== "api") throw new Error(`unexpected gh ${args.join(" ")}`);
    const method = rest.includes("--method") ? rest[rest.indexOf("--method") + 1] : "GET";
    const path = rest.find((arg) => arg.startsWith("repos/"));
    const field = (name) => {
      const flag = rest.findIndex(
        (arg, index) => (arg === "-f" || arg === "-F") && rest[index + 1].startsWith(`${name}=`),
      );
      return flag === -1 ? undefined : rest[flag + 1].slice(name.length + 1);
    };
    const byId = path.match(/\/releases\/(\d+)$/);
    if (path.startsWith(`repos/${REPO}/releases?`) && method === "GET") {
      return JSON.stringify([state.releases]);
    }
    if (byId) {
      const found = state.releases.find((entry) => entry.id === Number(byId[1]));
      if (!found) throw notFound();
      if (method === "GET") return JSON.stringify(found);
      // Listed, but deleted by someone else before this call reached it.
      if (method === "DELETE" && vanished.includes(found.id)) throw notFound();
      if (method === "DELETE") {
        state.releases = state.releases.filter((entry) => entry !== found);
        return "";
      }
      if (method === "PATCH") {
        if (field("draft") === "false") {
          found.draft = false;
          found.published_at = "2026-12-02T03:30:00Z";
          state.tags.add(found.tag_name);
        }
        return JSON.stringify(found);
      }
    }
    if (path === `repos/${REPO}/releases` && method === "POST") {
      const created = release({
        tag: field("tag_name"),
        draft: field("draft") === "true",
        assets: [],
      });
      created.target_commitish = field("target_commitish");
      created.name = field("name");
      state.releases.push(created);
      return JSON.stringify(created);
    }
    // A tag lookup, as tagCommit makes it: the tag's commit, or 404 when there is no such tag.
    const tagLookup = path.match(/\/git\/ref\/tags\/(.+)$/);
    if (tagLookup && method === "GET") {
      // The API failing (a 502, a rate limit), not answering "no such tag".
      if (unreadableTags.includes(tagLookup[1])) throw new Error("gh: Bad Gateway (HTTP 502)");
      if (!state.tags.has(tagLookup[1])) throw notFound();
      return JSON.stringify({ object: { type: "commit", sha: "c0ffee0" } });
    }
    const tagRef = path.match(/\/git\/refs\/tags\/(.+)$/);
    if (tagRef && method === "DELETE") {
      if (!state.tags.delete(tagRef[1])) throw notFound();
      return "";
    }
    throw new Error(`unexpected gh ${args.join(" ")}`);
  };
  return { gh, state };
}

const deletes = (calls) => calls.filter((call) => call.includes("--method DELETE"));

describe("which installers a nightly needs", () => {
  /** Given every matrix leg's installers, when they are checked, then nothing is missing. */
  it("finds nothing missing on a nightly every platform finished", () => {
    expect(missingPlatforms(COMPLETE)).toEqual([]);
  });

  /**
   * Given a nightly whose Windows leg built the NSIS installer only (the MSI bundler refuses a
   * pre-release version such as 0.3.0-nightly.412, so Windows nightlies ship NSIS only, #583 C3)
   * When it is checked
   * Then nothing is missing.
   */
  it("finds nothing missing on a nightly without an MSI", () => {
    expect(missingPlatforms(COMPLETE.filter((name) => !name.endsWith(".msi")))).toEqual([]);
  });

  /** Given a nightly whose Windows leg failed, when it is checked, then Windows is missing. */
  it("names Windows when its installers are not there", () => {
    expect(missingPlatforms(MAC_AND_LINUX).join(" ")).toMatch(/Windows/);
  });

  /** Given a release only the Windows leg uploaded to, when it is checked, then macOS and Linux are missing. */
  it("names macOS and Linux on a Windows-only release", () => {
    const missing = missingPlatforms(WINDOWS).join(" ");
    expect(missing).toMatch(/macOS/);
    expect(missing).toMatch(/Linux/);
  });

  /** Given one Intel macOS build missing, when it is checked, then that leg is named: each leg counts. */
  it("names one missing macOS architecture", () => {
    const missing = missingPlatforms(
      COMPLETE.filter((name) => !name.includes("_x64.dmg") && !name.includes("_x64.app")),
    );
    expect(missing.join(" ")).toMatch(/macOS x64/);
    expect(missing.join(" ")).not.toMatch(/macOS arm64/);
  });
});

describe("whether the scheduled nightly builds", () => {
  const published = release({ tag: "nightly-20261201-e128a84", day: 1 });
  const A = "e128a84b058700b358404526cac176d15778f222";
  const B = "0fcbbeed9609c65db2117c25c3ba84b189179d20";
  /** The commit each tag points at, as the git refs API answers; null when it cannot be read. */
  const tagsAt = (commits) => (tag) => commits[tag] ?? null;

  /** Given the newest published nightly's tag points at this commit, when the schedule fires, then nothing is built. */
  it("skips when develop has not moved since the last published nightly", () => {
    expect(shouldBuild([published], A, tagsAt({ [published.tag_name]: A })).build).toBe(false);
  });

  /** Given develop moved past the newest published nightly, when the schedule fires, then it builds. */
  it("builds when develop moved", () => {
    expect(shouldBuild([published], B, tagsAt({ [published.tag_name]: A })).build).toBe(true);
  });

  /** Given no published nightly at all, when the schedule fires, then it builds. */
  it("builds when there is no published nightly", () => {
    expect(shouldBuild([], B, tagsAt({})).build).toBe(true);
  });

  /**
   * Given a manual override that named its tag after develop's commit A but built commit B, when
   * the schedule fires at A, then it builds: what the tag points at decides, not its name.
   */
  it("compares with the commit the tag points at, not the sha in its name", () => {
    const override = release({ tag: `nightly-20261202-${A.slice(0, 7)}`, day: 2 });
    expect(shouldBuild([override], A, tagsAt({ [override.tag_name]: B })).build).toBe(true);
  });

  /** Given the newest nightly's tag cannot be read, when the schedule fires, then it builds rather than skip a night on a guess. */
  it("builds when the newest nightly's commit cannot be read", () => {
    expect(shouldBuild([published], A, tagsAt({})).build).toBe(true);
  });

  /**
   * Given an older nightly at this commit listed first, a newer published one at another commit,
   * and a draft and a stable release at this commit, when the schedule fires, then only the
   * newest *published* nightly counts, so it builds.
   */
  it("compares with the newest published nightly only", () => {
    const releases = [
      release({ tag: "nightly-20261120-c5abe70", day: 20 }),
      release({ tag: "nightly-20261201-e128a84", day: 21 }),
      release({ tag: "nightly-20261202-c5abe70", draft: true, day: 22 }),
      release({ tag: "v0.2.0", day: 23 }),
    ];
    const commits = {
      "nightly-20261120-c5abe70": B,
      "nightly-20261201-e128a84": A,
      "nightly-20261202-c5abe70": B,
      "v0.2.0": B,
    };
    expect(shouldBuild(releases, B, tagsAt(commits)).build).toBe(true);
  });
});

describe("the one draft every platform uploads to", () => {
  const request = {
    repo: REPO,
    tag: "nightly-20261202-0fcbbee",
    sha: "0fcbbeed00",
    name: "Openfoot Manager Nightly",
    body: "notes",
  };

  /** Given no release for the tag, when the draft is created, then exactly one draft prerelease exists, at the build's commit. */
  it("creates one draft at the commit and returns its id", () => {
    const { gh, state } = fakeGh([]);
    const id = createDraft(gh, request);
    const created = state.releases.filter((entry) => entry.tag_name === request.tag);
    expect(created).toHaveLength(1);
    expect(created[0]).toMatchObject({ id, draft: true, target_commitish: request.sha });
  });

  /**
   * Given drafts an earlier attempt left for the same tag (the race made two), when the draft is
   * created again, then those go first, so there is still one draft per tag.
   */
  it("replaces drafts an earlier attempt left for the tag", () => {
    const left = [
      release({ tag: request.tag, draft: true, assets: WINDOWS }),
      release({ tag: request.tag, draft: true, assets: MAC_AND_LINUX }),
    ];
    const { gh, state } = fakeGh(left);
    const id = createDraft(gh, request);
    expect(
      state.releases.filter((entry) => entry.tag_name === request.tag).map((entry) => entry.id),
    ).toEqual([id]);
  });

  /** Given the tag is already published, when the draft is created, then it refuses and changes nothing. */
  it("refuses a tag that is already published", () => {
    const { gh, state } = fakeGh([release({ tag: request.tag })]);
    expect(() => createDraft(gh, request)).toThrow(/already published/);
    expect(deletes(state.calls)).toEqual([]);
    expect(state.releases).toHaveLength(1);
  });

  /**
   * Given a stable v0.4.0 draft with its installers and notes, when a nightly run is dispatched
   * with release_tag=v0.4.0, then it is refused and that draft survives untouched: a stable tag
   * is built by the stable workflow, and only the nightly namespace has drafts replaced.
   */
  it("refuses a stable tag and never touches its draft", () => {
    const stable = { ...release({ tag: "v0.4.0", draft: true }), body: "0.4.0 release notes" };
    const { gh, state } = fakeGh([stable]);
    expect(() => createDraft(gh, { ...request, tag: "v0.4.0" })).toThrow(/stable/);
    expect(deletes(state.calls)).toEqual([]);
    expect(state.releases).toEqual([stable]);
  });

  /**
   * Given a draft for an override tag outside the nightly-<date>-<sha> namespace, when the draft
   * is created, then it refuses rather than delete a release nothing says belongs to the nightly.
   */
  it("never replaces a draft outside the nightly namespace", () => {
    const other = release({ tag: "nightly/retry+build.1", draft: true });
    const { gh, state } = fakeGh([other]);
    expect(() => createDraft(gh, { ...request, tag: "nightly/retry+build.1" })).toThrow(
      /nightly-<date>-<sha>/,
    );
    expect(deletes(state.calls)).toEqual([]);
    expect(state.releases).toHaveLength(1);
  });

  /**
   * Given an override tag outside the nightly-<date>-<sha> namespace and no release for it, when
   * the draft is created, then it is refused: a failed run could not discard such a draft.
   */
  it("refuses a tag outside the nightly namespace even with no draft", () => {
    const { gh, state } = fakeGh([]);
    expect(() => createDraft(gh, { ...request, tag: "nightly/retry+build.1" })).toThrow(
      /nightly-<date>-<sha>/,
    );
    expect(state.releases).toEqual([]);
  });

  /**
   * Given a nightly tag naming another commit than the one being built, when the draft is
   * created, then it is refused: the schedule and the history read the tag as that commit.
   */
  it("refuses a tag that names another commit", () => {
    const { gh, state } = fakeGh([]);
    expect(() => createDraft(gh, { ...request, tag: "nightly-20261202-abc1234" })).toThrow(
      /abc1234/,
    );
    expect(state.releases).toEqual([]);
  });

  /** Given a draft, when a platform is about to upload, then it may. */
  it("lets a platform upload to its draft", () => {
    const draft = release({ tag: request.tag, draft: true });
    expect(() => assertDraft(fakeGh([draft]).gh, REPO, draft.id)).not.toThrow();
  });

  /** Given the release was published or removed meanwhile, when a re-run platform is about to upload, then it stops: a platform never creates or changes a public release. */
  it("stops a platform whose release is no longer a draft", () => {
    const published = release({ tag: request.tag });
    expect(() => assertDraft(fakeGh([published]).gh, REPO, published.id)).toThrow(/not a draft/);
    expect(() => assertDraft(fakeGh([]).gh, REPO, 4242)).toThrow(/4242/);
  });
});

describe("publishing a finished nightly", () => {
  /** Given every platform's installers on the draft, when finalize runs, then that release is published. */
  it("publishes a complete draft by its id", () => {
    const draft = release({ tag: "nightly-20261202-0fcbbee", draft: true });
    const { gh, state } = fakeGh([draft]);
    publishDraft(gh, { repo: REPO, id: draft.id, name: "n", body: "b" });
    expect(state.releases[0].draft).toBe(false);
  });

  /** Given a draft without Windows, when finalize runs, then it refuses, names Windows, and publishes nothing. */
  it("leaves an incomplete draft unpublished", () => {
    const draft = release({ tag: "nightly-20261202-0fcbbee", draft: true, assets: MAC_AND_LINUX });
    const { gh, state } = fakeGh([draft]);
    expect(() => checkAssets(gh, REPO, draft.id)).toThrow(/Windows/);
    expect(() => publishDraft(gh, { repo: REPO, id: draft.id, name: "n", body: "b" })).toThrow(
      /Windows/,
    );
    expect(state.calls.some((call) => call.includes("--method PATCH"))).toBe(false);
    expect(state.releases[0].draft).toBe(true);
  });
});

describe("sweeping the drafts earlier runs left", () => {
  // 1 Nov 03:00 is when release() dates its fixtures; a day later the grace has long passed.
  const NOW = new Date("2026-11-02T03:00:00Z");

  /** Given a nightly draft an earlier run left a day ago (its discard job never ran, as on run 852), when the next nightly creates its draft, then that draft is deleted by its id, and no tag is touched. */
  it("deletes a nightly draft an earlier run left", () => {
    const left = release({ tag: "nightly-20261101-49118f8", draft: true, assets: WINDOWS });
    const { gh, state } = fakeGh([left]);

    sweepStaleDrafts(gh, REPO, { now: NOW });

    expect(deletes(state.calls)).toEqual([`api --method DELETE repos/${REPO}/releases/${left.id}`]);
  });

  /** Given a nightly draft made an hour ago, which may belong to a build still running, when the sweep runs, then it is left alone. */
  it("leaves a draft young enough to belong to a running build", () => {
    const running = release({ tag: "nightly-20261102-abcdef1", draft: true, day: 2, hour: 2 });
    const { gh, state } = fakeGh([running]);

    sweepStaleDrafts(gh, REPO, { now: NOW });

    expect(deletes(state.calls)).toEqual([]);
  });

  /** Given a published nightly, a stable release's draft and a nightly draft whose tag exists, all old, when the sweep runs, then none of them is deleted. */
  it("never deletes a published nightly, a stable draft or a tagged draft", () => {
    const published = release({ tag: "nightly-20261101-aaaaaaa" });
    const stable = release({ tag: "v0.4.0", draft: true });
    const tagged = release({ tag: "nightly-20261101-bbbbbbb", draft: true });
    const { gh, state } = fakeGh([published, stable, tagged], { tags: [tagged.tag_name] });

    sweepStaleDrafts(gh, REPO, { now: NOW });

    expect(deletes(state.calls)).toEqual([]);
  });

  /** Given an old nightly draft whose tag lookup fails (the API errs, rather than answering that there is no such tag), when the sweep runs, then the draft is left and the sweep says it could not check: a failed lookup is not proof there is no tag. */
  it("leaves a draft whose tag it could not check", () => {
    const left = release({ tag: "nightly-20261101-49118f8", draft: true, assets: WINDOWS });
    const { gh, state } = fakeGh([left], { unreadableTags: [left.tag_name] });

    const lines = sweepStaleDrafts(gh, REPO, { now: NOW });

    expect(deletes(state.calls)).toEqual([]);
    expect(lines.join("\n")).toMatch(/could not check/i);
  });
});

describe("discarding an unfinished nightly", () => {
  /** Given the run's draft, when the run did not finish, then that release is deleted and no tag is touched (a draft has none). */
  it("deletes the run's draft by its id", () => {
    const draft = release({ tag: "nightly-20261201-dfb5cc8", draft: true, assets: MAC_AND_LINUX });
    const { gh, state } = fakeGh([draft]);
    discardDraft(gh, REPO, draft.id);
    expect(deletes(state.calls)).toEqual([
      `api --method DELETE repos/${REPO}/releases/${draft.id}`,
    ]);
  });

  /** Given the release was published, when the cleanup runs, then it is left alone. */
  it("never deletes a published nightly", () => {
    const published = release({ tag: "nightly-20261201-d5b8665" });
    const { gh, state } = fakeGh([published]);
    discardDraft(gh, REPO, published.id);
    expect(deletes(state.calls)).toEqual([]);
  });

  /** Given the release is already gone, when the cleanup runs, then there is nothing to do. */
  it("treats a release that is gone as done", () => {
    const { gh, state } = fakeGh([]);
    expect(() => discardDraft(gh, REPO, 4242)).not.toThrow();
    expect(deletes(state.calls)).toEqual([]);
  });

  /** Given a stable-tag override run through the nightly workflow, when it fails, then its draft stays for a person to look at. */
  it("never deletes a stable tag's draft", () => {
    const draft = release({ tag: "v0.4.0", draft: true });
    const { gh, state } = fakeGh([draft]);
    discardDraft(gh, REPO, draft.id);
    expect(deletes(state.calls)).toEqual([]);
  });
});

describe("whether the nightly finalize published is the newest", () => {
  /** Given the nightly finalize just published is the newest published nightly, when finalize reaches the metadata step, then it is the newest, and its metadata becomes the latest. */
  it("calls the newest published nightly the newest", () => {
    const older = release({ tag: "nightly-20261129-aaaaaaa", day: 29 });
    const newest = release({ tag: "nightly-20261130-bbbbbbb", day: 30 });

    expect(newestNightly([older, newest], newest.id).newest).toBe(true);
  });

  /** Given an older nightly's finalize re-run after a newer nightly was published, when it reaches the metadata step, then it is not the newest, naming the newer nightly: its metadata must not move the website's latest nightly back. */
  it("is not the newest for an older nightly re-run after a newer one", () => {
    const older = release({ tag: "nightly-20261129-aaaaaaa", day: 29 });
    const newest = release({ tag: "nightly-20261130-bbbbbbb", day: 30 });

    const decision = newestNightly([older, newest], older.id);

    expect(decision.newest).toBe(false);
    expect(decision.reason).toMatch(/nightly-20261130-bbbbbbb/);
  });

  /** Given a newer draft (a run still building), a stable release and the nightly feed, all after this nightly, when finalize reaches the metadata step, then none of them counts as a newer nightly. */
  it("counts only published nightlies as newer", () => {
    const nightly = release({ tag: "nightly-20261129-aaaaaaa", day: 29 });
    const others = [
      release({ tag: "nightly-20261130-bbbbbbb", day: 30, draft: true }),
      { ...release({ tag: "v0.3.0", day: 30 }), prerelease: false },
      release({ tag: "nightly-feed", day: 30, assets: ["latest.json"] }),
    ];

    expect(newestNightly([nightly, ...others], nightly.id).newest).toBe(true);
  });
});

describe("which nightly is the newest when publication and tag order disagree", () => {
  // A manual override carries an earlier tag date and was made first, but published last.
  const disagreeing = () => {
    const publishedFirst = release({ tag: "nightly-20261130-bbbbbbb", day: 30, hour: 3 });
    const publishedLast = {
      ...release({ tag: "nightly-20261129-aaaaaaa", day: 30, hour: 5 }),
      created_at: "2026-11-29T03:00:00Z",
    };
    return { publishedFirst, publishedLast };
  };

  /** Given a nightly with the later tag and creation date but published first, when its finalize is re-run after the other was published, then it is not the newest, whatever the list's order: publication time decides, not the tag or creation date. */
  it.each([
    ["listed in publication order", (a, b) => [a, b]],
    ["listed in reverse", (a, b) => [b, a]],
  ])("is not the newest for the nightly published first, %s", (_order, list) => {
    const { publishedFirst, publishedLast } = disagreeing();

    const decision = newestNightly(list(publishedFirst, publishedLast), publishedFirst.id);

    expect(decision.newest).toBe(false);
    expect(decision.reason).toMatch(/nightly-20261129-aaaaaaa is newer/);
  });

  /** Given the same two nightlies, when the one published last reaches the metadata step, then it is the newest, though its tag and creation date are the earlier ones. */
  it.each([
    ["listed in publication order", (a, b) => [a, b]],
    ["listed in reverse", (a, b) => [b, a]],
  ])("is the newest for the nightly published last, %s", (_order, list) => {
    const { publishedFirst, publishedLast } = disagreeing();

    expect(newestNightly(list(publishedFirst, publishedLast), publishedLast.id).newest).toBe(
      true,
    );
  });
});

describe("the newest-nightly command finalize runs", () => {
  /** Given a newer nightly published, when an older nightly's finalize runs newest-nightly, then the step output is newest=false; for the newest, newest=true. */
  it("gives the workflow newest=false for an older nightly and newest=true for the newest", () => {
    const older = release({ tag: "nightly-20261129-aaaaaaa", day: 29 });
    const newest = release({ tag: "nightly-20261130-bbbbbbb", day: 30 });
    const runFor = (nightly) =>
      runReleaseScript("nightly-releases.mjs", ["newest-nightly", String(nightly.id)], {
        releases: [older, newest],
      });

    const forOlder = runFor(older);
    const forNewest = runFor(newest);

    expect([forOlder.status, forOlder.outputs]).toEqual([0, { newest: "false" }]);
    expect([forNewest.status, forNewest.outputs]).toEqual([0, { newest: "true" }]);
  });
});

describe("whether a nightly is the newest when the list lags", () => {
  /** Given the release list still showing this nightly as a draft a moment after finalize published it (the list lags the publish), and an older published nightly, when finalize reaches the metadata step, then it is the newest: only a nightly with a publication time can be shown to be older. */
  it("is the newest when the list has not caught up with the publish", () => {
    const older = release({ tag: "nightly-20261129-aaaaaaa", day: 29 });
    const lagging = release({ tag: "nightly-20261130-bbbbbbb", day: 30, draft: true });

    expect(newestNightly([older, lagging], lagging.id).newest).toBe(true);
  });
});

describe("which tag a nightly may carry", () => {
  const sha = "0fcbbeed9609c65db2117c25c3ba84b189179d20";

  /** Given the tag the workflow makes for this commit, when it is checked, then it is accepted. */
  it("accepts nightly-<date>-<this commit>", () => {
    expect(nightlyTagProblem("nightly-20261202-0fcbbee", sha)).toBeNull();
  });

  /**
   * Given a manual override outside the nightly namespace, when it is checked, then it is refused
   * and the message names the form it must take.
   */
  it("refuses a tag outside the nightly namespace", () => {
    expect(nightlyTagProblem("nightly/retry+build.1", sha)).toMatch(/nightly-<date>-<sha>/);
  });

  /**
   * Given a manual override whose sha is not the commit being built, when it is checked, then it is
   * refused, naming both commits.
   */
  it("refuses a tag whose sha is not the commit being built", () => {
    const problem = nightlyTagProblem("nightly-20261202-abc1234", sha);
    expect(problem).toMatch(/abc1234/);
    expect(problem).toMatch(/0fcbbee/);
  });

  /** Given the full sha in place of its first seven characters, when it is checked, then it is refused. */
  it("refuses a sha longer than the seven characters the workflow writes", () => {
    expect(nightlyTagProblem(`nightly-20261202-${sha}`, sha)).not.toBeNull();
  });
});

describe("keeping the last 30 nightlies", () => {
  /** Given the website's nightly history, when retention keeps nightlies, then it keeps as many as the history lists. */
  it("keeps as many nightlies as the website's history lists", () => {
    expect(KEEP).toBe(30);
  });

  /** Given one published nightly over the limit, when retention runs, then the oldest goes, with its tag. */
  it("deletes the oldest published nightly over the limit, release and tag", () => {
    const nightlies = publishedNightlies(KEEP + 1);
    const plan = retentionPlan(nightlies);
    expect(plan.deletions.map((entry) => entry.tag)).toEqual([nightlies[KEEP].tag_name]);
    expect(plan.deletions[0].deleteTag).toBe(true);
  });

  /** Given drafts, stable releases and legacy tags beside 30 nightlies, when retention runs, then none of them counts or goes. */
  it("leaves drafts, stable releases and legacy tags to the clean-up", () => {
    const releases = [
      ...publishedNightlies(KEEP),
      release({ tag: "nightly-20261001-aaaaaaa", draft: true }),
      release({ tag: "v0.2.0" }),
      release({ tag: "nightly-develop-2026-07-22-f164fcd" }),
      release({ tag: "nightly" }),
    ];
    expect(retentionPlan(releases).deletions).toEqual([]);
  });

  /**
   * Given hundreds of nightlies over the limit (before the one-time clean-up ran), when retention
   * runs, then it deletes nothing and says so: that list is the clean-up's, for a person to review.
   */
  it("deletes nothing automatically when more than a handful are over the limit", () => {
    const { gh, state } = fakeGh(publishedNightlies(KEEP + MAX_AUTOMATIC_DELETIONS + 1));
    const outcome = runRetention(gh, REPO);
    expect(outcome.deleted).toEqual([]);
    expect(outcome.refused).toMatch(/clean-up/);
    expect(deletes(state.calls)).toEqual([]);
  });

  /** Given a few over the limit, when retention runs, then each goes: release by id, then its tag. */
  it("deletes a few over the limit, release and tag", () => {
    const nightlies = publishedNightlies(KEEP + 2);
    const { gh, state } = fakeGh(nightlies, { tags: nightlies.map((entry) => entry.tag_name) });
    const outcome = runRetention(gh, REPO);
    expect(outcome.deleted).toEqual([nightlies[KEEP].tag_name, nightlies[KEEP + 1].tag_name]);
    expect(state.tags.has(nightlies[KEEP].tag_name)).toBe(false);
    expect(state.releases).toHaveLength(KEEP);
  });
});

describe("a release deleted by someone else meanwhile", () => {
  /**
   * Given a nightly listed over the limit that someone deleted before retention reached it, and
   * its tag since reused by a rebuild, when retention deletes it, then the release is already gone
   * and its tag is left: a tag goes only with the release this run removed.
   */
  it("leaves the tag of a release this run did not remove", () => {
    const nightlies = publishedNightlies(KEEP + 1);
    const oldest = nightlies[KEEP];
    const { gh, state } = fakeGh(nightlies, {
      tags: nightlies.map((entry) => entry.tag_name),
      vanished: [oldest.id],
    });
    const outcome = runRetention(gh, REPO);
    expect(outcome.deleted).toEqual([]);
    expect(state.tags.has(oldest.tag_name)).toBe(true);
  });
});

describe("the one-time clean-up", () => {
  const now = new Date("2026-12-03T12:00:00Z");
  const recent = (tag, extra = {}) => release({ tag, ...extra });

  function world() {
    const complete = publishedNightlies(KEEP + 3);
    const incomplete = release({ tag: "nightly-20261111-659d768", day: 11, assets: MAC_AND_LINUX });
    const raceDraft = release({
      tag: "nightly-20261111-659d768",
      draft: true,
      day: 11,
      assets: WINDOWS,
    });
    const oldDraft = release({ tag: "nightly-20261130-84b5de7", draft: true, day: 30, hour: 1 });
    const runningDraft = {
      ...recent("nightly-20261203-1234567", { draft: true }),
      created_at: "2026-12-03T11:00:00Z",
    };
    const legacy = release({ tag: "nightly-develop-2026-07-22-f164fcd", day: 1 });
    const rolling = release({ tag: "nightly", day: 1 });
    const stable = release({ tag: "v0.2.0", day: 1, assets: ["x"] });
    const stableDraft = release({ tag: "v0.4.0", draft: true, day: 1 });
    return {
      complete,
      incomplete,
      raceDraft,
      oldDraft,
      runningDraft,
      legacy,
      rolling,
      stable,
      stableDraft,
    };
  }
  const all = (w) => [
    ...w.complete,
    w.incomplete,
    w.raceDraft,
    w.oldDraft,
    w.runningDraft,
    w.legacy,
    w.rolling,
    w.stable,
    w.stableDraft,
  ];
  const byReason = (plan, reason) =>
    plan.deletions.filter((entry) => entry.reason === reason).map((entry) => entry.tag);

  /** Given nightly drafts, when the clean-up is planned, then each is listed by id, without its tag, except one made in the last hours (a build may be running). */
  it("lists old drafts, not a running build's", () => {
    const w = world();
    const plan = cleanupPlan(all(w), { now });
    expect(byReason(plan, "draft").sort()).toEqual(
      [w.incomplete.tag_name, w.oldDraft.tag_name].sort(),
    );
    expect(
      plan.deletions.filter((entry) => entry.reason === "draft").every((entry) => !entry.deleteTag),
    ).toBe(true);
    expect(plan.deletions.map((entry) => entry.id)).not.toContain(w.runningDraft.id);
  });

  /** Given a published nightly missing platforms, when the clean-up is planned, then it is listed with its tag and what it lacks. */
  it("lists published nightlies missing platforms, with their tags", () => {
    const w = world();
    const entry = cleanupPlan(all(w), { now }).deletions.find(
      (candidate) => candidate.id === w.incomplete.id,
    );
    expect(entry).toMatchObject({ reason: "incomplete", deleteTag: true });
    expect(entry.detail).toMatch(/Windows/);
  });

  /** Given more than 30 complete published nightlies, when the clean-up is planned, then the 30 newest stay and the rest are listed. */
  it("keeps the 30 newest complete nightlies", () => {
    const w = world();
    const plan = cleanupPlan(all(w), { now });
    expect(byReason(plan, "beyond-30")).toEqual(
      w.complete.slice(KEEP).map((entry) => entry.tag_name),
    );
    expect(plan.kept).toEqual(w.complete.slice(0, KEEP).map((entry) => entry.tag_name));
  });

  /** Given the old rolling and nightly-develop releases, when the clean-up is planned, then they are listed as legacy; stable releases never are. */
  it("lists legacy nightly tags and never a stable one", () => {
    const w = world();
    const plan = cleanupPlan(all(w), { now });
    expect(byReason(plan, "legacy").sort()).toEqual([
      "nightly",
      "nightly-develop-2026-07-22-f164fcd",
    ]);
    expect(plan.deletions.map((entry) => entry.tag)).not.toContain("v0.2.0");
    expect(plan.deletions.map((entry) => entry.tag)).not.toContain("v0.4.0");
  });

  /** Given the newest published nightly is itself incomplete, when the clean-up is planned, then it refuses: the fix has not yet published one complete nightly. */
  it("refuses until the newest published nightly is complete", () => {
    const w = world();
    const broken = {
      ...release({ tag: "nightly-20261203-bad0bad", assets: WINDOWS }),
      published_at: "2026-12-03T03:30:00Z",
    };
    expect(() => cleanupPlan([...all(w), broken], { now })).toThrow(/complete/);
  });

  /** Given the reviewed plan, when it is applied, then exactly those releases go, and each published one's tag. */
  it("applies exactly the reviewed plan", () => {
    const w = world();
    const plan = cleanupPlan(all(w), { now });
    const { gh, state } = fakeGh(all(w), {
      tags: all(w)
        .filter((entry) => !entry.draft)
        .map((entry) => entry.tag_name),
    });
    const outcome = applyCleanup(gh, REPO, plan);
    expect(outcome.deleted).toHaveLength(plan.deletions.length);
    expect(state.releases.map((entry) => entry.id).sort()).toEqual(
      all(w)
        .filter((entry) => !plan.deletions.some((planned) => planned.id === entry.id))
        .map((entry) => entry.id)
        .sort(),
    );
    expect(state.tags.has(w.incomplete.tag_name)).toBe(false);
    expect(state.tags.has("v0.2.0")).toBe(true);
  });

  /** Given a release that changed since the review (a draft that was published), when the plan is applied, then it is skipped, not deleted. */
  it("skips a release whose state changed since the review", () => {
    const w = world();
    const plan = cleanupPlan(all(w), { now });
    const changed = all(w).map((entry) =>
      entry.id === w.oldDraft.id ? { ...entry, draft: false } : entry,
    );
    const { gh, state } = fakeGh(changed);
    const outcome = applyCleanup(gh, REPO, plan);
    expect(outcome.skipped.map((entry) => entry.id)).toEqual([w.oldDraft.id]);
    expect(state.releases.some((entry) => entry.id === w.oldDraft.id)).toBe(true);
  });

  /** Given a plan applied once already, when it is applied again, then what is gone counts as done and nothing fails. */
  it("can be applied twice", () => {
    const w = world();
    const plan = cleanupPlan(all(w), { now });
    const { gh } = fakeGh(all(w), {
      tags: all(w)
        .filter((entry) => !entry.draft)
        .map((entry) => entry.tag_name),
    });
    applyCleanup(gh, REPO, plan);
    const again = applyCleanup(gh, REPO, plan);
    expect(again.deleted).toEqual([]);
    expect(again.gone).toHaveLength(plan.deletions.length);
  });

  /**
   * Given a plan applied once, and the same tag then rebuilt as a new published release (a new
   * id), when the plan is applied again, then the planned id is gone and nothing else is touched:
   * not the new release, and not the tag it now owns.
   */
  it("leaves a rebuilt release and its tag alone on a repeat apply", () => {
    const w = world();
    const plan = cleanupPlan(all(w), { now });
    const { gh, state } = fakeGh(all(w), {
      tags: all(w)
        .filter((entry) => !entry.draft)
        .map((entry) => entry.tag_name),
    });
    applyCleanup(gh, REPO, plan);
    const rebuilt = release({ tag: w.incomplete.tag_name, day: 12 });
    state.releases.push(rebuilt);
    state.tags.add(rebuilt.tag_name);
    const before = state.calls.length;

    const again = applyCleanup(gh, REPO, plan);

    expect(deletes(state.calls.slice(before))).toEqual([]);
    expect(state.tags.has(rebuilt.tag_name)).toBe(true);
    expect(state.releases).toContain(rebuilt);
    expect(again.gone.map((entry) => entry.id)).toContain(w.incomplete.id);
  });
});
