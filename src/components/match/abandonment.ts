import type { CompactMatchEventData } from "../../store/types";

/** The event that ends a match because its side has too few players left, by the engine's name. */
export const MATCH_ABANDONED = "MatchAbandoned";

/** How a match ended before its time: whose players ran out, and when. */
export interface Abandonment {
  minute: number;
  shortSide: "Home" | "Away" | "Both";
}

/** How the match of these events was abandoned, or null for one played to its end. */
export function abandonmentOf(
  events: readonly Pick<CompactMatchEventData, "minute" | "event_type" | "side">[],
): Abandonment | null {
  const endings = events.filter((event) => event.event_type === MATCH_ABANDONED);
  if (endings.length === 0) return null;
  const [{ minute, side }] = endings;
  return { minute, shortSide: endings.length > 1 ? "Both" : side };
}
