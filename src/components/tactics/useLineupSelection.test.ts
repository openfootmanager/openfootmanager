import { act, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { makePlayer } from "../../test-utils/tacticsTabFixtures";
import { useLineupSelection } from "./useLineupSelection";

function fixture(persistStartingXI: (ids: string[]) => Promise<boolean>) {
  const starter = makePlayer("starter", "Defender", { match_day_eligible: true });
  const bench = makePlayer("bench", "Defender", { match_day_eligible: true });
  const playersById = new Map([
    [starter.id, starter],
    [bench.id, bench],
  ]);
  return renderHook(() =>
    useLineupSelection({
      playersById,
      startingXiIds: ["starter"],
      persistStartingXI,
    }),
  );
}

describe("useLineupSelection", () => {
  /**
   * Given a starter and a bench player picked for a swap
   * When the swap is confirmed and the write is saved
   * Then the selection is cleared.
   */
  it("confirms a starter-for-bench swap and clears the selection after a saved write", async () => {
    const persist = vi.fn().mockResolvedValue(true);
    const { result } = fixture(persist);

    act(() => {
      void result.current.handleLineupPlayerClick("starter", "xi");
    });
    act(() => {
      void result.current.handleLineupPlayerClick("bench", "bench");
    });

    expect(result.current.canConfirmSwap).toBe(true);

    await act(async () => {
      await result.current.handleConfirmSwap();
    });

    expect(persist).toHaveBeenCalledWith(["bench"]);
    expect(result.current.selectedPlayerId).toBeNull();
    expect(result.current.comparePlayerId).toBeNull();
  });

  /**
   * Given a starter and a bench player picked for a swap
   * When the swap is confirmed and the write is refused
   * Then both picks stay selected.
   */
  it("keeps the selection when the write is refused", async () => {
    const persist = vi.fn().mockResolvedValue(false);
    const { result } = fixture(persist);

    act(() => {
      void result.current.handleLineupPlayerClick("starter", "xi");
    });
    act(() => {
      void result.current.handleLineupPlayerClick("bench", "bench");
    });

    await act(async () => {
      await result.current.handleConfirmSwap();
    });

    expect(persist).toHaveBeenCalledWith(["bench"]);
    expect(result.current.selectedPlayerId).toBe("starter");
    expect(result.current.comparePlayerId).toBe("bench");
  });
});
