import { act, renderHook } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import {
  DEFAULT_SQUAD_LIST_SORT_STATE,
  DEFAULT_SQUAD_ROSTER_FILTERS,
  EMPTY_SQUAD_LIST_QUERY,
  type SquadListSortState,
  type SquadRosterFilters,
  isSquadQueryActive,
  useSquadListState,
} from "./SquadRosterView.state";

const SORT_BY_OVR: SquadListSortState = { sortKey: "ovr", sortDir: "desc" };
const FILTERED: SquadRosterFilters = {
  query: { ...EMPTY_SQUAD_LIST_QUERY, search: "mid" },
  statusFilter: "xi",
};

describe("useSquadListState", () => {
  /**
   * Given a roster that starts with the defaults
   * When the sort and then the filters are changed, with nothing re-rendered in between
   * Then both changes are kept: neither overwrites the other.
   */
  it("keeps a sort and a filter change made one after the other", () => {
    const { result } = renderHook(() => useSquadListState(1));

    act(() => {
      result.current.setSort(SORT_BY_OVR);
      result.current.setFilters(FILTERED);
    });

    expect(result.current.sort).toEqual(SORT_BY_OVR);
    expect(result.current.filters).toEqual(FILTERED);
  });

  /**
   * Given a roster sorted and filtered in one career
   * When the page renders again for the same career
   * Then the sort and the filters are what was chosen.
   */
  it("keeps the sort and the filters while the career is the same", () => {
    const { result, rerender } = renderHook(({ token }) => useSquadListState(token), {
      initialProps: { token: 1 },
    });
    act(() => {
      result.current.setSort(SORT_BY_OVR);
      result.current.setFilters(FILTERED);
    });

    rerender({ token: 1 });

    expect(result.current.sort).toEqual(SORT_BY_OVR);
    expect(result.current.filters).toEqual(FILTERED);
  });

  /**
   * Given a roster sorted and filtered in one career
   * When a different career is installed (another career token)
   * Then the very next render shows the default sort and filters, not the old career's.
   */
  it("starts both afresh when a different career is installed", () => {
    const { result, rerender } = renderHook(({ token }) => useSquadListState(token), {
      initialProps: { token: 1 },
    });
    act(() => {
      result.current.setSort(SORT_BY_OVR);
      result.current.setFilters(FILTERED);
    });

    rerender({ token: 2 });

    expect(result.current.sort).toEqual(DEFAULT_SQUAD_LIST_SORT_STATE);
    expect(result.current.filters).toEqual(DEFAULT_SQUAD_ROSTER_FILTERS);
  });

  /**
   * Given a roster that was reset by a different career
   * When one thing is changed in the new career
   * Then only that changes, and nothing of the old career comes back.
   */
  it("changes one of the two in the new career without bringing the old one back", () => {
    const { result, rerender } = renderHook(({ token }) => useSquadListState(token), {
      initialProps: { token: 1 },
    });
    act(() => {
      result.current.setSort(SORT_BY_OVR);
      result.current.setFilters(FILTERED);
    });
    rerender({ token: 2 });

    act(() => result.current.setFilters({ ...FILTERED, statusFilter: "bench" }));

    expect(result.current.filters.statusFilter).toBe("bench");
    expect(result.current.sort).toEqual(DEFAULT_SQUAD_LIST_SORT_STATE);
  });
});

describe("isSquadQueryActive", () => {
  /**
   * Given the empty query, and one that only searches for blanks
   * When asked whether it narrows the squad
   * Then it does not: there is nothing to ask the backend.
   */
  it("is not active for an empty query or a blank search", () => {
    expect(isSquadQueryActive(EMPTY_SQUAD_LIST_QUERY)).toBe(false);
    expect(isSquadQueryActive({ ...EMPTY_SQUAD_LIST_QUERY, search: "   " })).toBe(false);
  });

  /**
   * Given a query with a position, or a single age or rating bound
   * When asked whether it narrows the squad
   * Then it does, a bound of zero included.
   */
  it("is active for a position or any single bound, zero included", () => {
    const narrowed = [
      { positions: [{ exact: "LeftBack" }] },
      { age_min: 0 },
      { age_max: 30 },
      { ovr_min: 60 },
      { ovr_max: 70 },
    ];

    for (const patch of narrowed) {
      expect(isSquadQueryActive({ ...EMPTY_SQUAD_LIST_QUERY, ...patch })).toBe(true);
    }
  });
});
