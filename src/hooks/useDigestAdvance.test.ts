import { describe, expect, it, vi, beforeEach } from "vitest";
import { renderHook, act } from "@testing-library/react";

import { useDigestAdvance } from "./useDigestAdvance";
import type { OneDayResponse } from "../services/advanceTimeService";
import { type GameStateData, useGameStore } from "../store/gameStore";

vi.mock("../services/advanceTimeService", () => ({
  advanceOneDay: vi.fn(),
}));
vi.mock("../components/dashboard/advanceRecap", () => ({
  buildAdvanceRecap: vi.fn().mockReturnValue({
    advancedTo: "2026-09-02",
    matches: [],
    transfers: [],
    news: [],
    inbox: [],
    hasEvents: false,
  }),
  detectAttentionEvents: vi.fn().mockReturnValue([]),
}));

const { advanceOneDay } = await import("../services/advanceTimeService");
const { detectAttentionEvents } = await import("../components/dashboard/advanceRecap");
const mockedAdvanceOneDay = vi.mocked(advanceOneDay);
const mockedDetectAttentionEvents = vi.mocked(detectAttentionEvents);

function gameOn(date: string): GameStateData {
  return { clock: { current_date: `${date}T00:00:00Z` } } as unknown as GameStateData;
}

/** A game the real store can hold, of the career with this token. */
function storedCareer(career_token: number): GameStateData {
  return {
    ...gameOn("2026-08-31"),
    career_token,
    manager: { id: "manager-1", nationality: "GB", team_id: null, career_history: [] },
    teams: [],
    players: [],
    staff: [],
    news: [],
    messages: [],
    league: null,
  } as unknown as GameStateData;
}

function makeAdvancedResponse(date: string): OneDayResponse {
  return { action: "advanced", date, results: [], game: gameOn(date) };
}

function makeMatchDayResponse(date: string): OneDayResponse {
  return { action: "match_day", date, results: [], game: gameOn(date) };
}

describe("useDigestAdvance", () => {
  const setGameState = vi.fn();
  const onFired = vi.fn();

  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("starts not running and with empty entries", () => {
    const { result } = renderHook(() => useDigestAdvance(setGameState, onFired));
    expect(result.current.isRunning).toBe(false);
    expect(result.current.entries).toEqual([]);
    expect(result.current.stopReason).toBeNull();
    expect(result.current.isVisible).toBe(false);
  });

  it("accumulates entries for each advanced day until match_day stop", async () => {
    mockedAdvanceOneDay
      .mockResolvedValueOnce(makeAdvancedResponse("2026-09-01"))
      .mockResolvedValueOnce(makeAdvancedResponse("2026-09-02"))
      .mockResolvedValueOnce(makeMatchDayResponse("2026-09-03"));

    const { result } = renderHook(() => useDigestAdvance(setGameState, onFired));

    await act(async () => {
      await result.current.startDigest();
    });

    expect(result.current.isRunning).toBe(false);
    expect(result.current.entries).toHaveLength(2);
    expect(result.current.entries[0].date).toBe("2026-09-01");
    expect(result.current.entries[1].date).toBe("2026-09-02");
    expect(result.current.stopReason).toEqual({ kind: "match_day" });
    expect(result.current.isVisible).toBe(true);
  });

  // Given the weekly auto-save failing inside one day's advance; when the digest runs; then the
  // failure reaches the screen through the callback, once (#1181).
  it("passes an auto-save failure on to the screen", async () => {
    mockedAdvanceOneDay
      .mockResolvedValueOnce({
        ...makeAdvancedResponse("2026-09-01"),
        auto_save_error: "be.error.autoSave.failed",
      })
      .mockResolvedValueOnce(makeMatchDayResponse("2026-09-02"));
    const onAutoSaveFailed = vi.fn();

    const { result } = renderHook(() => useDigestAdvance(setGameState, onFired, onAutoSaveFailed));
    await act(async () => {
      await result.current.startDigest();
    });

    expect(onAutoSaveFailed).toHaveBeenCalledTimes(1);
    expect(onAutoSaveFailed).toHaveBeenCalledWith("be.error.autoSave.failed");
  });

  it("stops with blocked reason and surfaces blockers", async () => {
    mockedAdvanceOneDay.mockResolvedValueOnce({
      action: "blocked",
      date: "2026-09-01",
      blockers: [
        {
          id: "injured_xi",
          severity: "warn",
          tab: "Squad",
          text_key: "notifications.blockers.injuredXi",
          text_params: { count: "2", players: "Barbosa, Silva" },
        },
      ],
      results: [],
      game: gameOn("2026-09-01"),
    });

    const { result } = renderHook(() => useDigestAdvance(setGameState, onFired));

    await act(async () => {
      await result.current.startDigest();
    });

    expect(result.current.stopReason).toMatchObject({ kind: "blocked" });
    if (result.current.stopReason?.kind === "blocked") {
      expect(result.current.stopReason.blockers).toHaveLength(1);
    }
    expect(result.current.entries).toHaveLength(0);
  });

  /**
   * Given the day-by-day digest waiting for a day's answer when an agent loads another career
   * When the answer comes
   * Then the run ends there: no day of the new career is played, and nothing of the old one shows
   */
  it("plays no further day once another career is loaded", async () => {
    useGameStore.getState().setGameState(storedCareer(1));
    mockedAdvanceOneDay.mockImplementationOnce(async () => {
      useGameStore.getState().setGameState(storedCareer(2));
      return makeAdvancedResponse("2026-09-01");
    });
    const { result } = renderHook(() => useDigestAdvance(setGameState, onFired));

    await act(async () => {
      await result.current.startDigest();
    });

    expect(mockedAdvanceOneDay).toHaveBeenCalledOnce();
    expect(setGameState).not.toHaveBeenCalled();
    expect(result.current.isVisible).toBe(false);
  });

  it("calls onFired and sets fired stop reason when manager is dismissed", async () => {
    mockedAdvanceOneDay.mockResolvedValueOnce({
      action: "fired",
      date: "2026-09-01",
      results: [],
      game: { clock: { current_date: "2026-09-02T00:00:00Z" } } as never,
    });

    const { result } = renderHook(() => useDigestAdvance(setGameState, onFired));

    await act(async () => {
      await result.current.startDigest();
    });

    expect(onFired).toHaveBeenCalledOnce();
    expect(result.current.stopReason).toEqual({ kind: "fired" });
  });

  it("stops with an event reason when a day produces an attention event", async () => {
    mockedAdvanceOneDay
      .mockResolvedValueOnce(makeAdvancedResponse("2026-09-01"))
      .mockResolvedValueOnce(makeAdvancedResponse("2026-09-02"));
    mockedDetectAttentionEvents.mockReturnValueOnce([]).mockReturnValueOnce(["userTransfer"]);

    const { result } = renderHook(() => useDigestAdvance(setGameState, onFired));

    await act(async () => {
      await result.current.startDigest();
    });

    // The loop stops after the eventful day: no third advance call.
    expect(mockedAdvanceOneDay).toHaveBeenCalledTimes(2);
    expect(result.current.entries).toHaveLength(2);
    expect(result.current.stopReason).toEqual({
      kind: "event",
      events: ["userTransfer"],
    });
    expect(result.current.isRunning).toBe(false);
  });

  it("resuming after an event stop keeps the accumulated feed", async () => {
    mockedAdvanceOneDay.mockResolvedValueOnce(makeAdvancedResponse("2026-09-01"));
    mockedDetectAttentionEvents.mockReturnValueOnce(["highPriorityInbox"]);

    const { result } = renderHook(() => useDigestAdvance(setGameState, onFired));

    await act(async () => {
      await result.current.startDigest();
    });
    expect(result.current.entries).toHaveLength(1);

    mockedAdvanceOneDay
      .mockResolvedValueOnce(makeAdvancedResponse("2026-09-02"))
      .mockResolvedValueOnce(makeMatchDayResponse("2026-09-03"));

    await act(async () => {
      await result.current.startDigest({ resume: true });
    });

    expect(result.current.entries.map((entry) => entry.date)).toEqual(["2026-09-01", "2026-09-02"]);
    expect(result.current.stopReason).toEqual({ kind: "match_day" });
  });

  it("showStaticDigest presents a finished batch advance in the feed", () => {
    const { result } = renderHook(() => useDigestAdvance(setGameState, onFired));

    const entry = {
      date: "2026-09-01",
      recap: {
        advancedTo: "2026-09-02",
        matches: [],
        transfers: [],
        news: [],
        inbox: [],
        hasEvents: false,
        userTransferInWindow: false,
        userNewsInWindow: false,
      },
    };

    act(() => {
      result.current.showStaticDigest([entry], { kind: "match_day" });
    });

    expect(result.current.entries).toEqual([entry]);
    expect(result.current.stopReason).toEqual({ kind: "match_day" });
    expect(result.current.isRunning).toBe(false);
    expect(result.current.isVisible).toBe(true);
  });

  it("dismissDigest resets all state", async () => {
    mockedAdvanceOneDay.mockResolvedValueOnce(makeMatchDayResponse("2026-09-01"));

    const { result } = renderHook(() => useDigestAdvance(setGameState, onFired));

    await act(async () => {
      await result.current.startDigest();
    });

    expect(result.current.stopReason).not.toBeNull();

    act(() => {
      result.current.dismissDigest();
    });

    expect(result.current.entries).toEqual([]);
    expect(result.current.stopReason).toBeNull();
    expect(result.current.isVisible).toBe(false);
  });
});
