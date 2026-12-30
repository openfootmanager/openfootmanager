import { useMemo, useState } from "react";

import { usePositionTable } from "../../hooks/usePositionGroups";
import { countryName } from "../../lib/countries";
import { foldForSearch } from "../../lib/searchText";
import {
  nextSort,
  type SortDirection,
  type SortState,
  type SortValue,
  sortRows,
} from "../../lib/sortRows";
import type { HallOfFameLegendData } from "../../store/types";

export const LEGENDS_PER_PAGE = 20;

export type LegendSortKey =
  | "ranking"
  | "name"
  | "titles"
  | "appearances"
  | "goals"
  | "assists"
  | "finalSeason";

/** A legend and his place in the backend's ranking; 1 is the greatest. */
export type RankedLegend = HallOfFameLegendData & { rank: number };

/** A legend with the text a search reads in him, folded once for the whole archive. */
type ListedLegend = RankedLegend & { searched: string };

const SORT_VALUES: Record<LegendSortKey, (legend: RankedLegend) => SortValue> = {
  ranking: (legend) => legend.rank,
  name: (legend) => legend.full_name,
  titles: (legend) => legend.titles,
  appearances: (legend) => legend.appearances,
  goals: (legend) => legend.goals,
  assists: (legend) => legend.assists,
  finalSeason: (legend) => legend.final_season,
};

/** A name and the ranking start at the top (A, first place); a figure starts with the most. */
export const startsAscending = (key: LegendSortKey) => key === "name" || key === "ranking";

const RANKING: SortState<LegendSortKey> = { key: "ranking", direction: "asc" };

/**
 * What the legends list shows: searched by name or nationality, narrowed to a position group,
 * sorted (the backend's ranking until asked otherwise), one page at a time.
 */
export function useLegendList(legends: HallOfFameLegendData[], locale: string) {
  const positions = usePositionTable();
  const [search, setSearch] = useState("");
  const [group, setGroup] = useState("");
  const [sort, setSort] = useState(RANKING);
  const [asked, setPage] = useState(1);

  // Memoised: the archive only grows, and a page turn must not name, fold and sort it all again.
  const ranked = useMemo(
    () =>
      legends.map((legend, index): ListedLegend => {
        const nation = countryName(legend.football_nation || legend.nationality, locale) ?? "";
        const searched = foldForSearch(`${legend.full_name}\n${nation}`);
        return { ...legend, rank: index + 1, searched };
      }),
    [legends, locale],
  );
  const needle = foldForSearch(search.trim());
  const sorted = useMemo(() => {
    const matching = ranked.filter(
      (legend) =>
        legend.searched.includes(needle) &&
        (!group || positions.groupOf(legend.position) === group),
    );
    return sortRows(matching, SORT_VALUES[sort.key], sort.direction, locale);
  }, [ranked, needle, group, positions, sort, locale]);
  const totalPages = Math.max(1, Math.ceil(sorted.length / LEGENDS_PER_PAGE));
  const page = Math.min(asked, totalPages);

  const changeSort = (next: SortState<LegendSortKey>) => {
    setSort(next);
    setPage(1);
  };

  return {
    search,
    group,
    groups: positions.lines(),
    sort,
    page,
    totalPages,
    total: sorted.length,
    rows: sorted.slice((page - 1) * LEGENDS_PER_PAGE, page * LEGENDS_PER_PAGE),
    setPage,
    changeSearch(next: string) {
      setSearch(next);
      setPage(1);
    },
    changeGroup(next: string) {
      setGroup(next);
      setPage(1);
    },
    /** A column header's click. */
    toggleSort(key: LegendSortKey) {
      const first: SortDirection = startsAscending(key) ? "asc" : "desc";
      changeSort(nextSort(sort, key, first));
    },
    /** The cards' sort control, which names the field and the direction. */
    chooseSort(key: LegendSortKey, ascending: boolean) {
      changeSort({ key, direction: ascending ? "asc" : "desc" });
    },
  };
}
