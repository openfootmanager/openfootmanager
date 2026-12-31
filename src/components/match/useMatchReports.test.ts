import { renderHook, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fetchMatchReport } from "../../services/scheduleService";
import type { CompactMatchReportData } from "../../store/types";
import { matchKey, useMatchReports } from "./useMatchReports";

vi.mock("../../services/scheduleService", () => ({ fetchMatchReport: vi.fn() }));

describe("useMatchReports", () => {
  afterEach(() => vi.restoreAllMocks());

  // Given two matches of a round, one of whose reports cannot be read
  // When the screen asks for both
  // Then the other match keeps its report
  it("keeps the round's other reports when one cannot be read", async () => {
    vi.spyOn(console, "warn").mockImplementation(() => undefined);
    const report = { total_minutes: 94 } as CompactMatchReportData;
    vi.mocked(fetchMatchReport).mockImplementation(async (_competitionId, fixtureId) => {
      if (fixtureId === "unreadable") throw new Error("be.error.liveMatch.fixtureNotFound");
      return report;
    });
    const unreadable = { competitionId: "league1", fixtureId: "unreadable" };
    const read = { competitionId: "league1", fixtureId: "read" };

    const { result } = renderHook(() => useMatchReports([unreadable, read]));

    await waitFor(() =>
      expect(result.current).toEqual({ [matchKey(unreadable)]: null, [matchKey(read)]: report }),
    );
  });
});
