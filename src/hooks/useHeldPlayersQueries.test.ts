import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { PLAYERS_OPENING_QUERY } from "../components/players/playersOpeningQuery";
import { useHeldPlayersPage, useHeldPlayersQueries } from "./useHeldPlayersQueries";

vi.mock("../services/playersService", () => ({ fetchPlayersPage: vi.fn() }));
const { fetchPlayersPage } = await import("../services/playersService");

describe("useHeldPlayersQueries", () => {
  beforeEach(() => {
    vi.mocked(fetchPlayersPage)
      .mockReset()
      .mockReturnValue(new Promise(() => {}));
  });

  const dashboard = () =>
    renderHook(({ career }) => useHeldPlayersQueries(career), { initialProps: { career: 1 } });
  const open = (held: ReturnType<typeof useHeldPlayersQueries>, list: "players" | "scouting") =>
    renderHook(() => useHeldPlayersPage(list, PLAYERS_OPENING_QUERY, held));

  /**
   * Given a search typed in the Players list
   * When the list is closed and opened again, and the scouting one is opened
   * Then the first finds its search, and the second starts from its own opening one.
   */
  it("keeps what each list was asked while it is closed", () => {
    const { result } = dashboard();
    const first = open(result.current, "players");
    act(() => first.result.current.patchQuery({ search: "ricci" }));
    first.unmount();

    expect(open(result.current, "players").result.current.query.search).toBe("ricci");
    expect(open(result.current, "scouting").result.current.query.search).toBeNull();
  });

  /**
   * Given a search typed in one career
   * When another career is loaded
   * Then its list opens with no search.
   */
  it("forgets them with the career they were asked in", () => {
    const { result, rerender } = dashboard();
    const first = open(result.current, "players");
    act(() => first.result.current.patchQuery({ search: "ricci" }));
    first.unmount();

    rerender({ career: 2 });

    expect(open(result.current, "players").result.current.query.search).toBeNull();
  });
});
