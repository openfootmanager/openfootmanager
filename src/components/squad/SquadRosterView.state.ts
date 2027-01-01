import { useState } from "react";

import { knownAttributes, type PlayerAttribute } from "../../lib/playerAttributes";
import type { PlayersPageQuery } from "../../services/playersService";

export const SQUAD_FIT_STATUS_OPTIONS = [
  ["naturalFit", "squad.naturalFit"],
  ["needsCover", "squad.needsCover"],
  ["outOfPosition", "squad.outOfPosition"],
] as const;

export type FilterScope =
  | "all"
  | "xi"
  | "bench"
  | "injured"
  | (typeof SQUAD_FIT_STATUS_OPTIONS)[number][0];

/** What the shared player filters set; the backend answers who of the squad passes them. */
export type SquadListQuery = Pick<
  PlayersPageQuery,
  "search" | "positions" | "age_min" | "age_max" | "ovr_min" | "ovr_max"
>;

export interface SquadRosterFilters {
  query: SquadListQuery;
  /** The squad's own views (the eleven, the bench, fit, injured), applied on top of the query. */
  statusFilter: FilterScope;
}

export const EMPTY_SQUAD_LIST_QUERY: SquadListQuery = {
  search: null,
  positions: [],
  age_min: null,
  age_max: null,
  ovr_min: null,
  ovr_max: null,
};

export const DEFAULT_SQUAD_ROSTER_FILTERS: SquadRosterFilters = {
  query: EMPTY_SQUAD_LIST_QUERY,
  statusFilter: "all",
};

/** Whether the query narrows the squad at all: if not, there is nothing to ask the backend. */
export function isSquadQueryActive(query: SquadListQuery): boolean {
  return (
    Boolean(query.search?.trim()) ||
    query.positions.length > 0 ||
    [query.age_min, query.age_max, query.ovr_min, query.ovr_max].some((bound) => bound !== null)
  );
}

export interface SquadRosterFilterControl {
  value: SquadRosterFilters;
  onChange: (filters: SquadRosterFilters) => void;
}

/** The dashboard owns filters when the roster can be replaced by a player profile. */
export function useSquadRosterFilters(control?: SquadRosterFilterControl) {
  const [localFilters, setLocalFilters] = useState(DEFAULT_SQUAD_ROSTER_FILTERS);
  const filters = control?.value ?? localFilters;
  const update = control?.onChange ?? setLocalFilters;
  return {
    ...filters,
    patchQuery: (patch: Partial<SquadListQuery>) =>
      update({ ...filters, query: { ...filters.query, ...patch } }),
    setStatusFilter: (statusFilter: FilterScope) => update({ ...filters, statusFilter }),
    clearFilters: () => update(DEFAULT_SQUAD_ROSTER_FILTERS),
  };
}

export type SquadListSortKey =
  | "jersey"
  | "name"
  | "pos"
  | "age"
  | "condition"
  | "morale"
  | "ovr"
  | "contract"
  | PlayerAttribute;

interface SquadColumnSort {
  sortKey: SquadListSortKey;
  sortDir: "asc" | "desc";
}

export interface SquadListSortState extends SquadColumnSort {
  /** The columns sorted by before this one, the latest first: each orders the ties of the last. */
  before?: readonly SquadColumnSort[];
}

/** The columns where low to high comes first; in the others (figures) the best does. */
const LOW_FIRST: readonly SquadListSortKey[] = ["jersey", "name", "pos", "age", "contract"];

/**
 * The sort after a column is asked for: the same one turns round, another starts in its own first
 * direction and leaves its ties in the order the list had.
 */
export function nextSquadSort(
  current: SquadListSortState,
  key: SquadListSortKey,
): SquadListSortState {
  if (current.sortKey === key) {
    return { ...current, sortDir: current.sortDir === "asc" ? "desc" : "asc" };
  }
  const { before = [], ...latest } = current;
  return {
    sortKey: key,
    sortDir: LOW_FIRST.includes(key) ? "asc" : "desc",
    before: [latest, ...before.filter(({ sortKey }) => sortKey !== key)],
  };
}

/**
 * Default: sort by position — starters first (XI members top), then by
 * natural_position in football-canonical order (GK → back line → midfield →
 * forwards), then by OVR desc so the strongest at each slot rises within its
 * cluster. This gives a "who plays where" view at a glance without the user
 * having to touch the sort headers.
 */
export const DEFAULT_SQUAD_LIST_SORT_STATE: SquadListSortState = {
  sortKey: "pos",
  sortDir: "asc",
};

/**
 * The sort among the columns the list has now. An attribute's column can go in more ways than the
 * user taking it away (a settings save that fails puts the old choice back), and a list is never left
 * in the order of a column that is not there to say so: without the one it is sorted by, it is in
 * its first order.
 */
export function sortByShownColumns(
  sort: SquadListSortState,
  shown: readonly PlayerAttribute[],
): SquadListSortState {
  const isGone = ({ sortKey }: SquadColumnSort) =>
    knownAttributes([sortKey]).some((attribute) => !shown.includes(attribute));
  if (isGone(sort)) return DEFAULT_SQUAD_LIST_SORT_STATE;
  return sort.before?.some(isGone)
    ? { ...sort, before: sort.before.filter((earlier) => !isGone(earlier)) }
    : sort;
}

interface HeldSquadList {
  careerToken: number;
  sort: SquadListSortState;
  filters: SquadRosterFilters;
}

const freshSquadList = (careerToken: number): HeldSquadList => ({
  careerToken,
  sort: DEFAULT_SQUAD_LIST_SORT_STATE,
  filters: DEFAULT_SQUAD_ROSTER_FILTERS,
});

/**
 * The roster's sort and filters, kept by the one owner (the dashboard) so that a visit to a
 * player's profile, which replaces the roster, does not lose them. They belong to the career they
 * were chosen in: once a different career is installed (a new `careerToken`) both are the defaults
 * again. The held state is compared with the token as it is read, not reset in an effect, so a
 * render never shows another career's sort or filters.
 */
export function useSquadListState(careerToken: number) {
  const [held, setHeld] = useState(() => freshSquadList(careerToken));
  const current = held.careerToken === careerToken ? held : freshSquadList(careerToken);
  const update = (change: Partial<Pick<HeldSquadList, "sort" | "filters">>) =>
    setHeld((previous) => ({
      ...(previous.careerToken === careerToken ? previous : freshSquadList(careerToken)),
      ...change,
    }));
  return {
    sort: current.sort,
    filters: current.filters,
    setSort: (sort: SquadListSortState) => update({ sort }),
    setFilters: (filters: SquadRosterFilters) => update({ filters }),
  };
}
