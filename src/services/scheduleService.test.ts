import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { fetchMatchReport } from "./scheduleService";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
const mockedInvoke = vi.mocked(invoke);

beforeEach(() => {
  mockedInvoke.mockReset();
});

describe("fetchMatchReport", () => {
  /**
   * Given a match with no report
   * When its report is asked for
   * Then the command is called with the career and both ids (camelCase on this side) and null
   *      comes back
   */
  it("asks the backend for one match's report", async () => {
    mockedInvoke.mockResolvedValueOnce(null);

    await expect(fetchMatchReport(7, "league", "f1")).resolves.toBeNull();
    expect(mockedInvoke).toHaveBeenCalledWith("get_match_report", {
      careerToken: 7,
      competitionId: "league",
      fixtureId: "f1",
    });
  });

  /**
   * Given a match the career does not have
   * When its report is asked for
   * Then the backend's translated error reaches the caller
   */
  it("passes on the backend's error", async () => {
    mockedInvoke.mockRejectedValueOnce("be.error.liveMatch.fixtureNotFound");

    await expect(fetchMatchReport(7, "league", "ghost")).rejects.toBe(
      "be.error.liveMatch.fixtureNotFound",
    );
  });
});
