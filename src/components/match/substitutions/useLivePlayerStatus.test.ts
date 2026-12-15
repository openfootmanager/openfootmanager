import { renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { LiveClubStatus } from "../../../store/generated/LiveClubStatus";
import { useLivePlayerStatus } from "./useLivePlayerStatus";

// A plain double, not `vi.fn()`: a spy records each result it returns, and for a rejected promise
// that bookkeeping must not be what the test ends up reporting.
const service = vi.hoisted(() => ({
  answer: undefined as undefined | (() => Promise<LiveClubStatus>),
  calls: 0,
}));
vi.mock("../../../services/liveMatchService", () => ({
  getLivePlayerStatus: () => {
    service.calls += 1;
    return service.answer ? service.answer() : Promise.resolve({ players: {} });
  },
}));

const tired = {
  condition: { band: "Exhausted", label_key: "be.condition.exhausted", tone: "low" },
  morale: 55,
} as const;

beforeEach(() => {
  service.answer = undefined;
  service.calls = 0;
});

describe("useLivePlayerStatus", () => {
  /**
   * Given the backend knows a player's condition band
   * When the hook is mounted
   * Then conditionOf answers with that band, and with nothing for a player it does not know.
   */
  it("answers a player's condition from the backend's figures", async () => {
    service.answer = () => Promise.resolve({ players: { p1: tired } });

    const { result } = renderHook(() => useLivePlayerStatus("minute-58"));

    await waitFor(() => expect(result.current.conditionOf("p1")?.band).toBe("Exhausted"));
    expect(result.current.conditionOf("nobody")).toBeUndefined();
  });

  /**
   * Given the backend holds a morale for a player
   * When the hook is mounted
   * Then moraleOf answers his own number, and nothing for a player it does not know.
   */
  it("answers a player's morale from the backend's figures", async () => {
    service.answer = () => Promise.resolve({ players: { p1: tired } });

    const { result } = renderHook(() => useLivePlayerStatus("minute-58"));

    await waitFor(() => expect(result.current.moraleOf("p1")).toBe(55));
    expect(result.current.moraleOf("nobody")).toBeUndefined();
  });

  /**
   * Given the figures were read once
   * When the match moves on (the revision changes)
   * Then they are read again, so a band never lags the minute.
   */
  it("reads again when the match moves on", async () => {
    const { rerender } = renderHook(({ revision }) => useLivePlayerStatus(revision), {
      initialProps: { revision: "minute-58" },
    });
    await waitFor(() => expect(service.calls).toBe(1));

    rerender({ revision: "minute-59" });

    await waitFor(() => expect(service.calls).toBe(2));
  });

  /**
   * Given a band read at one minute and the next minute's read not yet answered
   * When the match moves on
   * Then nothing is claimed for the player until the new answer arrives, rather than last minute's
   *      band beside this minute's number.
   */
  it("claims nothing while the figures for the new minute are on their way", async () => {
    service.answer = () => Promise.resolve({ players: { p1: tired } });
    const { rerender, result } = renderHook(({ revision }) => useLivePlayerStatus(revision), {
      initialProps: { revision: "minute-58" },
    });
    await waitFor(() => expect(result.current.conditionOf("p1")?.band).toBe("Exhausted"));
    service.answer = () => new Promise<LiveClubStatus>(() => undefined);

    rerender({ revision: "minute-59" });

    expect(result.current.conditionOf("p1")).toBeUndefined();
    expect(result.current.moraleOf("p1")).toBeUndefined();
  });

  /**
   * Given the backend refuses (the user only watches, or the match is gone)
   * When the hook is mounted
   * Then it answers nothing for everyone and does not throw.
   */
  it("answers nothing when the backend refuses", async () => {
    service.answer = () => Promise.reject(new Error("be.error.noLiveMatch"));
    const logged = vi.spyOn(console, "error").mockImplementation(() => {});

    const { result } = renderHook(() => useLivePlayerStatus("minute-58"));

    await waitFor(() => expect(logged).toHaveBeenCalled());
    expect(result.current.conditionOf("p1")).toBeUndefined();
    expect(result.current.moraleOf("p1")).toBeUndefined();
  });
});
