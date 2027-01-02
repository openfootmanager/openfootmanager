import { act, renderHook, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fetchMatchReport, type NamedMatchReport } from "../../services/scheduleService";
import type { CompactMatchReportData } from "../../store/types";
import { namedReport } from "../../test-utils/matchReport";
import { matchKey, type MatchReference, useMatchReports } from "./useMatchReports";

vi.mock("../../services/scheduleService", () => ({ fetchMatchReport: vi.fn() }));

const reportOf = (minutes: number) =>
  namedReport({ total_minutes: minutes } as CompactMatchReportData);

/** Leaves every request waiting. The function it returns answers the one for `match`. */
function holdRequests() {
  const waiting = new Map<string, (report: NamedMatchReport) => void>();
  vi.mocked(fetchMatchReport).mockImplementation(
    (_careerToken, competitionId, fixtureId) =>
      new Promise((resolve) => {
        waiting.set(matchKey({ competitionId, fixtureId }), resolve);
      }),
  );
  return async (match: MatchReference, report: NamedMatchReport) => {
    const resolve = waiting.get(matchKey(match));
    if (!resolve) throw new Error(`${matchKey(match)} was never asked for`);
    await act(async () => resolve(report));
  };
}

const CAREER = 7;
const firstRound = { competitionId: "league1", fixtureId: "first" };
const secondRound = { competitionId: "league1", fixtureId: "second" };

describe("useMatchReports", () => {
  afterEach(() => vi.restoreAllMocks());

  // Given two matches of a round, one of whose reports cannot be read
  // When the screen asks for both
  // Then the other match keeps its report
  it("keeps the round's other reports when one cannot be read", async () => {
    vi.spyOn(console, "warn").mockImplementation(() => undefined);
    const report = reportOf(94);
    vi.mocked(fetchMatchReport).mockImplementation(
      async (_careerToken, _competitionId, fixtureId) => {
        if (fixtureId === "unreadable") throw new Error("be.error.liveMatch.fixtureNotFound");
        return report;
      },
    );
    const unreadable = { competitionId: "league1", fixtureId: "unreadable" };
    const read = { competitionId: "league1", fixtureId: "read" };

    const { result } = renderHook(() => useMatchReports(CAREER, [unreadable, read]));

    await waitFor(() =>
      expect(result.current).toEqual({ [matchKey(unreadable)]: null, [matchKey(read)]: report }),
    );
  });

  // Given a round whose report has not come yet
  // When the screen moves to another round, whose report comes first
  // Then the late one does not take its place
  it("keeps the shown round's reports when an earlier round's come late", async () => {
    const answer = holdRequests();
    const { result, rerender } = renderHook(({ match }) => useMatchReports(CAREER, [match]), {
      initialProps: { match: firstRound },
    });

    rerender({ match: secondRound });
    await answer(secondRound, reportOf(95));
    await answer(firstRound, reportOf(91));

    expect(result.current).toEqual({ [matchKey(secondRound)]: reportOf(95) });
  });

  // Given a round whose report has not come yet
  // When the screen stops listing matches, and then the report comes
  // Then the screen holds no report
  it("holds no report that comes after the screen stopped listing matches", async () => {
    const answer = holdRequests();
    const { result, rerender } = renderHook(({ matches }) => useMatchReports(CAREER, matches), {
      initialProps: { matches: [firstRound] },
    });

    rerender({ matches: [] });
    await answer(firstRound, reportOf(91));

    expect(result.current).toEqual({});
  });

  // Given a round's report on screen
  // When another career, whose match has the same ids, takes the place of the one shown
  // Then the first career's report is gone at once, before the other's comes
  it("drops a career's reports as soon as another career is shown", async () => {
    const answer = holdRequests();
    const { result, rerender } = renderHook(({ career }) => useMatchReports(career, [firstRound]), {
      initialProps: { career: CAREER },
    });
    await answer(firstRound, reportOf(91));
    expect(result.current).toEqual({ [matchKey(firstRound)]: reportOf(91) });

    rerender({ career: CAREER + 1 });

    expect(result.current).toEqual({});
    expect(fetchMatchReport).toHaveBeenLastCalledWith(CAREER + 1, "league1", "first");
  });
});
