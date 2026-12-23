import { renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { ConditionStatus } from "../store/types";
import { resetConditionBandsCache, useConditionBands } from "./useConditionBands";

vi.mock("../services/squadService", () => ({ getConditionBands: vi.fn() }));

const { getConditionBands } = await import("../services/squadService");
const mockedBands = vi.mocked(getConditionBands);

const fair: ConditionStatus = { band: "Tiring", label_key: "be.condition.tiring", tone: "fair" };

beforeEach(() => {
  mockedBands.mockReset();
  resetConditionBandsCache();
});

describe("useConditionBands", () => {
  /**
   * Given a table that calls 90 tiring (nothing a TypeScript cut-off would say)
   * When the hook reads 90, and a fraction that rounds to it
   * Then there is no band until the table arrives, then the table's answer.
   */
  it("reads a condition's band from the backend's table and nowhere else", async () => {
    mockedBands.mockResolvedValue(Array.from({ length: 101 }, () => fair));

    const { result } = renderHook(() => useConditionBands());
    expect(result.current(90)).toBeUndefined();

    await waitFor(() => expect(result.current(90)).toEqual(fair));
    expect(result.current(89.6)).toEqual(fair);
    expect(mockedBands).toHaveBeenCalledTimes(1);
  });

  /**
   * Given a backend that answers with something that is not a table
   * When a screen asks for a band, and a later screen asks again
   * Then the first shows none and says why, and the second asks the backend afresh.
   */
  it("treats an answer that is not a table as a failed load", async () => {
    const consoleError = vi.spyOn(console, "error").mockImplementation(() => {});
    mockedBands.mockResolvedValueOnce(null as unknown as ConditionStatus[]);
    mockedBands.mockResolvedValue(Array.from({ length: 101 }, () => fair));

    const first = renderHook(() => useConditionBands());
    await waitFor(() => expect(consoleError).toHaveBeenCalledTimes(1));
    expect(first.result.current(90)).toBeUndefined();

    const second = renderHook(() => useConditionBands());
    await waitFor(() => expect(second.result.current(90)).toEqual(fair));
    expect(mockedBands).toHaveBeenCalledTimes(2);
    consoleError.mockRestore();
  });
});
