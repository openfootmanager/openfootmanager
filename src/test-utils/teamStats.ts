import type { TeamStats } from "../store/liveMatchTypes";

/** A side that has done nothing yet, for a snapshot fixture. */
export function emptyTeamStats(): TeamStats {
  return {
    goals: 0,
    shots: 0,
    shots_on_target: 0,
    shots_off_target: 0,
    shots_blocked: 0,
    passes_completed: 0,
    passes_intercepted: 0,
    tackles: 0,
    interceptions: 0,
    fouls: 0,
    corners: 0,
    free_kicks: 0,
    penalties: 0,
    yellow_cards: 0,
    red_cards: 0,
    possession_ticks: 0,
  };
}
