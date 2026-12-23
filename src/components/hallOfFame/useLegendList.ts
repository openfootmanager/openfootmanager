import { useState } from "react";

import { usePositionTable } from "../../hooks/usePositionGroups";
import { countryName } from "../../lib/countries";
import type { HallOfFameLegendData } from "../../store/types";
import type { SortDirection } from "../ui";

export const LEGENDS_PER_PAGE = 20;

export type LegendSortKey =
  | "name"
  | "titles"
  | "appearances"
  | "goals"
  | "assists"
  | "finalSeason";

export interface LegendSort {
  key: LegendSortKey;
  direction: SortDirection;
}

const FIGURES: Record<Exclude<LegendSortKey, "name">, (legend: HallOfFameLegendData) => number> = {
  titles: (legend) => legend.titles,
  appearances: (legend) => legend.appearances,
  goals: (legend) => legend.goals,
  assists: (legend) => legend.assists,
  finalSeason: (legend) => legend.final_season ?? 0,
};

function compareBy(sort: LegendSort) {
  const sign = sort.direction === "asc" ? 1 : -1;
  const { key } = sort;
  if (key === "name") {
    return (a: HallOfFameLegendData, b: HallOfFameLegendData) =>
      sign * a.full_name.localeCompare(b.full_name);
  }
  return (a: HallOfFameLegendData, b: HallOfFameLegendData) =>
    sign * (FIGURES[key](a) - FIGURES[key](b));
}

/**
 * What the legends list shows: searched by name or nationality, narrowed to a position group,
 * sorted by a header, one page at a time. Unsorted, it keeps the backend's ranking.
 */
export function useLegendList(legends: HallOfFameLegendData[], locale: string) {
  const positions = usePositionTable();
  const [search, setSearch] = useState("");
  const [group, setGroup] = useState("");
  const [sort, setSort] = useState<LegendSort | null>(null);
  const [asked, setPage] = useState(1);

  const needle = search.trim().toLocaleLowerCase(locale);
  const matching = legends.filter((legend) => {
    const nation = countryName(legend.football_nation || legend.nationality, locale) ?? "";
    const named = `${legend.full_name}\n${nation}`.toLocaleLowerCase(locale);
    return named.includes(needle) && (!group || positions.groupOf(legend.position) === group);
  });
  const ranked = sort ? [...matching].sort(compareBy(sort)) : matching;
  const totalPages = Math.max(1, Math.ceil(ranked.length / LEGENDS_PER_PAGE));
  const page = Math.min(asked, totalPages);

  return {
    search,
    group,
    groups: positions.lines(),
    sort,
    page,
    totalPages,
    total: ranked.length,
    rows: ranked.slice((page - 1) * LEGENDS_PER_PAGE, page * LEGENDS_PER_PAGE),
    setPage,
    changeSearch(next: string) {
      setSearch(next);
      setPage(1);
    },
    changeGroup(next: string) {
      setGroup(next);
      setPage(1);
    },
    /** A header's click: the first puts the best (or A) on top, the next turns it round. */
    toggleSort(key: LegendSortKey) {
      const first: SortDirection = key === "name" ? "asc" : "desc";
      const turned: SortDirection = sort?.direction === "asc" ? "desc" : "asc";
      setSort({ key, direction: sort?.key === key ? turned : first });
      setPage(1);
    },
  };
}
