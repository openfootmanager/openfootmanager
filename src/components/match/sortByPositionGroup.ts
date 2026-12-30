import type { PositionTable } from "../../lib/positionTable";
import type { EnginePlayerData } from "./types";

/**
 * Players in goalkeeper → defence → midfield → attack order, ties by name.
 *
 * The one ordering for every match-day list (the XI, the bench), so the
 * replacement for a position sits where the eye expects it. Returns a copy.
 */
export function sortByPositionGroup<T extends Pick<EnginePlayerData, "name" | "position">>(
  players: readonly T[],
  positions: PositionTable,
): T[] {
  return [...players].sort(
    (a, b) =>
      positions.lineRankOf(a.position) - positions.lineRankOf(b.position) ||
      a.name.localeCompare(b.name),
  );
}
