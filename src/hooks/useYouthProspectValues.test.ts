import { renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { getYouthProspectValues } from "../services/scoutingService";
import { useYouthProspectValues } from "./useYouthProspectValues";

vi.mock("../services/scoutingService", () => ({ getYouthProspectValues: vi.fn() }));
const mockedValues = vi.mocked(getYouthProspectValues);

beforeEach(() => {
  mockedValues.mockReset();
});

describe("useYouthProspectValues", () => {
  /**
   * Given a youth report on one prospect worth between 300,000 and 500,000
   * When the hook asks for it
   * Then it reads no values until the backend answers, then the backend's, keyed by prospect
   */
  it("reads no values until the backend answers, then its answer", async () => {
    const values = { "prospect-1": { from: 300_000, to: 500_000 } };
    mockedValues.mockResolvedValue(values);

    const { result } = renderHook(() => useYouthProspectValues("youth-scout-1", "r1"));

    expect(result.current).toEqual({});
    await waitFor(() => expect(result.current).toEqual(values));
    expect(mockedValues).toHaveBeenCalledWith("youth-scout-1");
  });

  /**
   * Given an open message that is no youth report
   * When the hook is used
   * Then it asks the backend nothing and reads no values
   */
  it("asks nothing when the open message is no youth report", () => {
    const { result } = renderHook(() => useYouthProspectValues(null, "r1"));

    expect(result.current).toEqual({});
    expect(mockedValues).not.toHaveBeenCalled();
  });
});
