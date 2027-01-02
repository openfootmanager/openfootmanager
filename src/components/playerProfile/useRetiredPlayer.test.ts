import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { fetchRetiredPlayer } from "../../services/retireesService";
import type { PlayerData } from "../../store/types";
import { useRetiredPlayer } from "./useRetiredPlayer";

vi.mock("../../services/retireesService", () => ({
  fetchRetiredPlayer: vi.fn(),
}));

const TODAY = "2039-08-01";

const mockedFetch = vi.mocked(fetchRetiredPlayer);

function retiree(id: string): PlayerData {
  return { id, full_name: `Retiree ${id}`, retired: true } as PlayerData;
}

describe("useRetiredPlayer", () => {
  beforeEach(() => {
    mockedFetch.mockReset();
  });

  /**
   * Given nobody selected, or a player who is in the roster (the caller passes null)
   * When the hook renders
   * Then nothing is fetched and nobody is returned
   */
  it("fetches nothing without an id", () => {
    const { result } = renderHook(() => useRetiredPlayer(null, TODAY));

    expect(result.current).toBeNull();
    expect(mockedFetch).not.toHaveBeenCalled();
  });

  /**
   * Given a selected retiree
   * When the backend answers
   * Then he is returned
   */
  it("returns the retiree once he has loaded", async () => {
    mockedFetch.mockResolvedValue(retiree("a"));

    const { result } = renderHook(() => useRetiredPlayer("a", TODAY));

    await waitFor(() => expect(result.current?.id).toBe("a"));
  });

  /**
   * Given retiree A loaded and a different retiree B selected whose fetch is still pending
   * When the hook renders for B
   * Then A is not shown under B's id; B is returned once he arrives
   */
  it("does not show the previous retiree under a new id while the new one loads", async () => {
    let resolveSecond: (player: PlayerData) => void = () => {};
    mockedFetch.mockResolvedValueOnce(retiree("a"));
    mockedFetch.mockReturnValueOnce(
      new Promise<PlayerData>((resolve) => {
        resolveSecond = resolve;
      }),
    );
    const { result, rerender } = renderHook(({ id }) => useRetiredPlayer(id, TODAY), {
      initialProps: { id: "a" },
    });
    await waitFor(() => expect(result.current?.id).toBe("a"));

    rerender({ id: "b" });

    expect(result.current).toBeNull();
    await act(async () => {
      resolveSecond(retiree("b"));
    });
    await waitFor(() => expect(result.current?.id).toBe("b"));
  });

  /**
   * Given a retiree A loaded and the selection then cleared
   * When the hook renders with no id
   * Then nobody is returned
   */
  it("returns nobody once the selection is cleared", async () => {
    mockedFetch.mockResolvedValue(retiree("a"));
    const { result, rerender } = renderHook(({ id }) => useRetiredPlayer(id, TODAY), {
      initialProps: { id: "a" as string | null },
    });
    await waitFor(() => expect(result.current?.id).toBe("a"));

    rerender({ id: null });

    expect(result.current).toBeNull();
  });

  /**
   * Given a retiree of 41 on show, when the game moves to his birthday,
   * then he is read again and is 42, and he stays on show while the answer is on its way.
   */
  it("reads him again when the game's date moves", async () => {
    let answer: (player: PlayerData) => void = () => {};
    mockedFetch.mockResolvedValueOnce({ ...retiree("a"), age: 41 });
    mockedFetch.mockReturnValueOnce(
      new Promise<PlayerData>((resolve) => {
        answer = resolve;
      }),
    );
    const { result, rerender } = renderHook(({ date }) => useRetiredPlayer("a", date), {
      initialProps: { date: TODAY },
    });
    await waitFor(() => expect(result.current?.age).toBe(41));

    rerender({ date: "2039-08-02" });
    expect(result.current?.age).toBe(41);
    await act(async () => answer({ ...retiree("a"), age: 42 }));

    expect(result.current?.age).toBe(42);
  });

  /**
   * Given a retiree on show, when the read for the next day fails, then he stays on show.
   */
  it("keeps him on show when reading him again fails", async () => {
    mockedFetch.mockResolvedValueOnce(retiree("a"));
    mockedFetch.mockRejectedValueOnce(new Error("no answer"));
    const { result, rerender } = renderHook(({ date }) => useRetiredPlayer("a", date), {
      initialProps: { date: TODAY },
    });
    await waitFor(() => expect(result.current?.id).toBe("a"));

    await act(async () => rerender({ date: "2039-08-02" }));

    expect(mockedFetch).toHaveBeenCalledTimes(2);
    expect(result.current?.id).toBe("a");
  });
});
