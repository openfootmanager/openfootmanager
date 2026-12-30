import type { StandingData } from "../store/gameStore";

type TableRecord = Pick<StandingData, "points" | "goals_for" | "goals_against">;

/** The store holds unsorted rows. Match domain::league::sort_standings without reordering them. */
export function sortedStandings<T extends TableRecord>(standings: readonly T[]): T[] {
  return [...standings].sort(
    (a, b) =>
      b.points - a.points ||
      b.goals_for - b.goals_against - (a.goals_for - a.goals_against) ||
      b.goals_for - a.goals_for,
  );
}
