import { describe, expect, it } from "vitest";

import { formatAppVersion } from "../../lib/appVersion";
import type { GameStateData } from "../../store/types";
import {
  EMPTY_DRAFT,
  composeReportText,
  describeCareer,
  describeBuild,
  describeBundle,
  describeContext,
  describeMachine,
  describeResolution,
  formatBytes,
  minutesToWait,
  missingRequiredFields,
  toUploadFailure,
} from "./ReportBugModal.helpers";

describe("missingRequiredFields", () => {
  it("names both required fields when the form is untouched", () => {
    expect(missingRequiredFields(EMPTY_DRAFT)).toEqual(["whatHappened", "expected"]);
  });

  it("treats whitespace as blank", () => {
    expect(missingRequiredFields({ ...EMPTY_DRAFT, whatHappened: "   " })).toContain(
      "whatHappened",
    );
  });

  it("does not require the optional steps field", () => {
    const filled = {
      ...EMPTY_DRAFT,
      whatHappened: "froze",
      expected: "should start",
    };

    expect(missingRequiredFields(filled)).toEqual([]);
  });
});

describe("formatBytes", () => {
  it("keeps small sizes in bytes", () => {
    expect(formatBytes(0, "en")).toBe("0 byte");
    expect(formatBytes(999, "en")).toBe("999 byte");
  });

  it("shows one decimal below ten so a size does not round away", () => {
    // "1 MB" for a 1.4 MB bundle understates it on the one screen that promises full disclosure.
    expect(formatBytes(1_468_006, "en")).toBe("1.4 MB");
  });

  it("drops the decimal above ten, where it is noise", () => {
    expect(formatBytes(24 * 1024 * 1024, "en")).toBe("24 MB");
  });

  it("steps up through the units", () => {
    expect(formatBytes(2048, "en")).toBe("2.0 kB");
    expect(formatBytes(3 * 1024 ** 3, "en")).toBe("3.0 GB");
  });

  it("does not invent a size it was not given", () => {
    expect(formatBytes(Number.NaN, "en")).toBe("—");
    expect(formatBytes(-1, "en")).toBe("—");
  });

  /**
   * Given the UI language is German or Russian
   * When a size is formatted
   * Then the decimal separator and the unit both follow it.
   */
  it("follows the UI language for the number and the unit", () => {
    expect(formatBytes(1_468_006, "de")).toBe("1,4 MB");
    expect(formatBytes(1_468_006, "ru")).toBe("1,4 МБ");
    expect(formatBytes(999, "ru")).toBe("999 Б");
  });
});

describe("describeMachine", () => {
  const diagnostics = {
    snapshot_id: "snap-1",
    app_version: "0.3.0",
    os: "linux",
    arch: "x86_64",
    webview_version: "2.50.1",
    log_directory: "~/.local/share/ofm/logs",
    crash_on_previous_run: false,
    has_active_save: false,
    log_files: [],
    save_bytes: null,
    unreadable_records: [],
    diagnostics_bytes: null,
    crash_record_bytes: null,
    channel: "nightly",
    commit: "abc1234",
    build_date: "20261130",
    display_version: "0.3.0-nightly.20261130+abc1234",
  };

  it("names the platform and the webview", () => {
    expect(describeMachine(diagnostics)).toBe("linux x86_64 · webview 2.50.1");
  });

  it("is empty until the backend has answered", () => {
    expect(describeMachine(null)).toBe("");
  });
});

describe("describeResolution", () => {
  it("formats a screen size", () => {
    expect(describeResolution({ width: 2560, height: 1440 })).toBe("2560x1440");
  });

  it("returns nothing rather than a nonsense size", () => {
    expect(describeResolution({ width: 0, height: 0 })).toBe("");
  });
});

describe("describeContext", () => {
  it("joins the career line and the frequency", () => {
    const out = describeContext("Every time", "Matchday 5, Wanderers FC");

    expect(out).toBe("Matchday 5, Wanderers FC\nEvery time");
  });

  it("skips a career line when no game is open", () => {
    expect(describeContext("Every time", "")).toBe("Every time");
  });
});

describe("describeBundle", () => {
  it("names the file and its size", () => {
    const out = describeBundle(
      {
        path: "/home/x/ofm-report.zip",
        bytes: 1_468_006,
        log_files: ["a.log"],
        included_save: false,
        included_crash: false,
      },
      "en",
    );

    expect(out).toBe("/home/x/ofm-report.zip (1.4 MB)");
  });
});

describe("composeReportText", () => {
  const LABELS = {
    whatHappened: "What happened",
    expected: "What did you expect",
    steps: "Steps to reproduce",
    frequencyLabel: "How often does it happen",
    frequency: "Every time",
    career: "Your career",
  };

  const filled = {
    ...EMPTY_DRAFT,
    whatHappened: "It froze",
    expected: "It should have started",
    steps: "1. Advance",
  };

  it("keeps everything the player wrote, at full length", () => {
    // This file is the copy that survives the URL being trimmed, so it must never be the one that
    // does the trimming.
    const long = "x".repeat(20_000);

    const out = composeReportText({ ...filled, whatHappened: long }, LABELS);

    expect(out).toContain(long);
  });

  it("labels each section so the file reads on its own", () => {
    const out = composeReportText(filled, LABELS);

    expect(out).toContain("## What happened");
    expect(out).toContain("It froze");
    expect(out).toContain("## Steps to reproduce");
    // The question as a heading, the answer underneath — not a heading that IS the answer.
    expect(out).toContain("## How often does it happen\n\nEvery time");
  });

  it("leaves out a section the player skipped", () => {
    const out = composeReportText({ ...filled, steps: "   " }, LABELS);

    expect(out).not.toContain("## Steps to reproduce");
    expect(out).toContain("## What happened");
  });

  it("carries the career line when there is one", () => {
    const out = composeReportText(filled, LABELS, "Boca Juniors · Primera 2026");

    expect(out).toContain("## Your career");
    expect(out).toContain("Boca Juniors · Primera 2026");
  });

  it("leaves the career heading out when no career is open", () => {
    expect(composeReportText(filled, LABELS)).not.toContain("## Your career");
  });
});

describe("describeCareer", () => {
  const gameState = {
    clock: { current_date: "2026-03-14", start_date: "2025-07-01" },
    manager: { team_id: "t1" },
    teams: [
      { id: "t1", name: "Boca Juniors" },
      { id: "t2", name: "River Plate" },
    ],
    league: { id: "l1", name: "Primera División", season: 2026 },
    package_lockfile: [{ id: "argentina-1962", version: "1.2.0", hash: "abc" }],
  } as unknown as GameStateData;

  it("names where the player was when it broke", () => {
    // What a triager needs to reproduce: the club, the competition, the in-game date, and above
    // all the packages the world was built from.
    expect(describeCareer(gameState)).toBe(
      "Boca Juniors · Primera División 2026 · 2026-03-14 · packages: argentina-1962@1.2.0",
    );
  });

  it("never names the manager", () => {
    // The manager's name is usually the player's own, and this line goes to a public issue.
    const named = {
      ...gameState,
      manager: { team_id: "t1", first_name: "Alice", last_name: "Sørensen" },
    } as unknown as GameStateData;

    expect(describeCareer(named)).not.toContain("Alice");
  });

  it("is empty with no career open", () => {
    expect(describeCareer(null)).toBe("");
  });

  it("drops the parts a world does not have", () => {
    const sparse = {
      clock: { current_date: "2026-03-14" },
      manager: { team_id: null },
      teams: [],
      league: null,
    } as unknown as GameStateData;

    expect(describeCareer(sparse)).toBe("2026-03-14");
  });
});

describe("toUploadFailure", () => {
  /**
   * Given a rejection that is the backend's failure object, a bare key, or a malformed wait
   * When it is normalised
   * Then the key and the numeric wait survive, and anything else gives no wait
   */
  it("reads the key and the wait from whatever the backend rejected with", () => {
    expect(toUploadFailure({ kind: "capacity", key: "k", retry_after_seconds: 90 })).toEqual({
      kind: "capacity",
      key: "k",
      retry_after_seconds: 90,
      detail: null,
    });
    expect(toUploadFailure("k")).toEqual({
      kind: "other",
      key: "k",
      retry_after_seconds: null,
      detail: null,
    });
    expect(toUploadFailure({ key: "k", retry_after_seconds: "soon" })).toEqual({
      kind: "other",
      key: "k",
      retry_after_seconds: null,
      detail: null,
    });
  });

  /**
   * Given a backend failure that carries what the server said
   * When it is normalised
   * Then the detail survives verbatim, and a blank or non-string detail becomes none
   */
  it("keeps the server's detail verbatim", () => {
    const detail = 'HTTP 422 · invalid · bundle: Entry "report.md" has a disallowed file type';
    expect(toUploadFailure({ kind: "rejected", key: "k", detail }).detail).toBe(detail);
    expect(toUploadFailure({ kind: "rejected", key: "k", detail: "  " }).detail).toBeNull();
    expect(toUploadFailure({ kind: "rejected", key: "k", detail: 422 }).detail).toBeNull();
  });
});

describe("minutesToWait", () => {
  /**
   * Given waits that are short, exact and just over a minute
   * When they are converted
   * Then they round up and are never less than one minute
   */
  it("rounds up and never says zero", () => {
    expect(minutesToWait(0)).toBe(1);
    expect(minutesToWait(30)).toBe(1);
    expect(minutesToWait(60)).toBe(1);
    expect(minutesToWait(61)).toBe(2);
    expect(minutesToWait(3600)).toBe(60);
  });
});

describe("describeBuild", () => {
  const base = {
    snapshot_id: "snap-1",
    app_version: "0.3.0",
    os: "linux",
    arch: "x86_64",
    webview_version: "2.50.1",
    log_directory: "",
    crash_on_previous_run: false,
    has_active_save: false,
    log_files: [],
    save_bytes: null,
    unreadable_records: [],
    diagnostics_bytes: null,
    crash_record_bytes: null,
    channel: "nightly",
    commit: "abc1234",
    build_date: "20261130",
    display_version: "0.3.0-nightly.20261130+abc1234",
  };

  /**
   * Given the diagnostics of a nightly build,
   * when the build is described for the preview,
   * then it is the display version the report carries, commit and date included.
   */
  it("names a nightly by its display version", () => {
    expect(describeBuild(base)).toBe("v0.3.0-nightly.20261130+abc1234");
  });

  /**
   * Given a stable release, whose display version is its bare semver,
   * when the build is described,
   * then the commit follows it, since the version alone does not say which build.
   */
  it("adds the commit to a stable release's bare version", () => {
    expect(
      describeBuild({ ...base, channel: "stable", display_version: "0.4.0", build_date: null }),
    ).toBe("v0.4.0 · abc1234");
  });

  /**
   * Given a local build with no commit,
   * when the build is described,
   * then it is the display version alone.
   */
  it("names a local build with no commit by its display version alone", () => {
    expect(
      describeBuild({
        ...base,
        channel: "dev",
        commit: null,
        build_date: null,
        display_version: "0.3.0-dev",
      }),
    ).toBe("v0.3.0-dev");
  });

  /**
   * Given a backend that has not answered yet,
   * when the build is described,
   * then it is the frontend's own label.
   */
  it("falls back to the frontend's label before the backend answers", () => {
    expect(describeBuild(null)).toBe(formatAppVersion());
  });
});
