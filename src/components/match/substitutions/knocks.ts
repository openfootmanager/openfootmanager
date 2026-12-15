import type { MatchEvent } from "../types";

/**
 * The minute each of `playerIds` last took a knock, from the match's Injury events. The screen
 * says it as a fact ("took a knock at 63'"); whether he can play on is not decided here.
 */
export function knockMinutes(
  events: readonly MatchEvent[],
  playerIds: ReadonlySet<string>,
): Record<string, number> {
  const minutes: Record<string, number> = {};
  for (const event of events) {
    if (event.event_type === "Injury" && event.player_id && playerIds.has(event.player_id)) {
      minutes[event.player_id] = event.minute;
    }
  }
  return minutes;
}
