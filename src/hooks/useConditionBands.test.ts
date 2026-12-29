import { act, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { ConditionStatus } from "../store/types";
import { cannedConditionStatus } from "../test-utils/conditionBands";
import { resetConditionBandsCache, useConditionBands } from "./useConditionBands";

vi.mock("../services/squadService", () => ({ getConditionBands: vi.fn() }));

const { getConditionBands } = await import("../services/squadService");
const mockedBands = vi.mocked(getConditionBands);

/** The backend's four steps, except that this table deliberately calls 90 tiring. */
const mixedTable = (): ConditionStatus[] =>
  Array.from({ length: 101 }, (_, condition) =>
    cannedConditionStatus(condition === 90 ? 72 : condition),
  );

beforeEach(() => {
  mockedBands.mockReset();
  resetConditionBandsCache();
});

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe("useConditionBands", () => {
  /**
   * Given a table that calls 90 tiring even though the usual band is fresh
   * When a screen reads 90 before and after the reply
   * Then the hook returns no status at first and then the supplied status in full.
   */
  it("follows the supplied entry even when it differs from the usual band", async () => {
    mockedBands.mockResolvedValue(mixedTable());

    const { result } = renderHook(() => useConditionBands());
    expect(result.current(90)).toBeUndefined();
    await waitFor(() =>
      expect(result.current(90)).toEqual({
        band: "Tiring",
        label_key: "be.condition.tiring",
        tone: "fair",
      }),
    );
    expect(mockedBands).toHaveBeenCalledTimes(1);
  });

  /**
   * Given all four bands in one table
   * When a screen reads the conditions either side of 25, 40 and 75
   * Then each value selects its own entry.
   */
  it("reads both sides of every band boundary", async () => {
    mockedBands.mockResolvedValue(mixedTable());
    const { result } = renderHook(() => useConditionBands());

    await waitFor(() => expect(result.current(24)).toBeDefined());
    const tones = [24, 25, 39, 40, 74, 75].map((value) => result.current(value)?.tone);
    expect(tones).toEqual(["bad", "low", "low", "fair", "fair", "good"]);
  });

  /**
   * Given a live condition between two entries with different tones
   * When the screen reads the fractional value
   * Then the tone comes from the nearest whole percentage.
   */
  it.each([
    [39.4, "low"],
    [74.6, "good"],
  ] as const)("rounds %s to the entry with tone %s", async (condition, tone) => {
    mockedBands.mockResolvedValue(mixedTable());
    const { result } = renderHook(() => useConditionBands());

    await waitFor(() => expect(result.current(condition)?.tone).toBe(tone));
  });

  /**
   * Given a request that rejects or throws before returning a promise
   * When the first retry delay passes with the same screen still open
   * Then its neutral condition changes to the band's tone without another mount.
   */
  it.each(["rejection", "synchronous throw"])(
    "retries a failed request after a %s while the screen stays mounted",
    async (failure) => {
      vi.useFakeTimers();
      vi.spyOn(console, "error").mockImplementation(() => {});
      mockedBands.mockImplementationOnce(() => {
        const error = new Error("busy");
        if (failure === "rejection") return Promise.reject(error);
        throw error;
      });
      mockedBands.mockResolvedValue(mixedTable());

      const { result } = renderHook(() => useConditionBands());
      await act(async () => {
        await vi.advanceTimersByTimeAsync(999);
      });
      expect(mockedBands).toHaveBeenCalledTimes(1);
      expect(result.current(30)).toBeUndefined();

      await act(async () => {
        await vi.advanceTimersByTimeAsync(1);
      });
      expect(result.current(30)?.tone).toBe("low");
      expect(mockedBands).toHaveBeenCalledTimes(2);
    },
  );

  /**
   * Given a backend that answers with something that is not a table
   * When a screen asks for a band, and a later screen asks again
   * Then the failure is reported and both screens receive the second request's table.
   */
  it("treats an answer that is not a table as a failed load", async () => {
    const consoleError = vi.spyOn(console, "error").mockImplementation(() => {});
    mockedBands.mockResolvedValueOnce(null as unknown as ConditionStatus[]);
    mockedBands.mockResolvedValue(mixedTable());

    const first = renderHook(() => useConditionBands());
    await waitFor(() => expect(consoleError).toHaveBeenCalledTimes(1));
    expect(first.result.current(90)).toBeUndefined();

    const second = renderHook(() => useConditionBands());
    await waitFor(() => expect(second.result.current(90)?.tone).toBe("fair"));
    expect(first.result.current(30)?.tone).toBe("low");
    expect(mockedBands).toHaveBeenCalledTimes(2);
  });
});
