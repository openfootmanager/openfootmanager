import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";

import {
  advanceTimeWithMode,
  checkBlockingActions,
  getStoppingBlockers,
  skipToMatchDay,
} from "./advanceTimeService";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

const mockedInvoke = vi.mocked(invoke);

describe("advanceTimeService", () => {
  beforeEach(() => {
    mockedInvoke.mockReset();
  });

  it("calls the advance-time backend command with the requested mode", async () => {
    const response = { action: "advanced", game: {}, results: [] };
    mockedInvoke.mockResolvedValueOnce(response);

    await expect(advanceTimeWithMode("delegate")).resolves.toBe(response);

    expect(mockedInvoke).toHaveBeenCalledWith("advance_time_with_mode", {
      mode: "delegate",
      careerToken: 0,
    });
  });

  it("returns blocker data when the blocker command succeeds", async () => {
    const blockers = [
      {
        id: "injured_xi",
        severity: "warn",
        tab: "Squad",
        text_key: "notifications.blockers.injuredXi",
        text_params: { count: "1", players: "Barbosa" },
      },
    ];
    mockedInvoke.mockResolvedValueOnce(blockers);

    await expect(checkBlockingActions("test")).resolves.toEqual(blockers);
    expect(mockedInvoke).toHaveBeenCalledWith("check_blocking_actions");
  });

  it("falls back to an empty blocker list when the blocker command fails", async () => {
    const consoleWarnSpy = vi.spyOn(console, "warn").mockImplementation(() => {});
    mockedInvoke.mockRejectedValueOnce(new Error("boom"));

    try {
      await expect(checkBlockingActions("test")).resolves.toEqual([]);
    } finally {
      consoleWarnSpy.mockRestore();
    }
  });

  /**
   * Given a blocker check that fails
   * When a screen asks what would stop time, to show it
   * Then the failure reaches it, and is not turned into an empty list
   */
  it("lets a screen know that the blockers could not be had", async () => {
    mockedInvoke.mockRejectedValueOnce(new Error("boom"));

    await expect(getStoppingBlockers()).rejects.toThrow("boom");
  });

  it("calls the skip-to-match-day backend command", async () => {
    const response = {
      action: "arrived",
      date: "2026-07-05",
      days_skipped: 3,
      reached_match_day: true,
      game: {},
      results: [],
    };
    mockedInvoke.mockResolvedValueOnce(response);

    await expect(skipToMatchDay()).resolves.toBe(response);
    expect(mockedInvoke).toHaveBeenCalledWith("skip_to_match_day", { careerToken: 0 });
  });
});
