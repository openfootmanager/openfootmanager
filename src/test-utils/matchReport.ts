import type { PlayerNameEntry } from "../services/competitionsService";
import type { NamedMatchReport } from "../services/scheduleService";
import type { CompactMatchReportData } from "../store/types";

/** A match's report as the backend answers it, beside its retired players' names. */
export function namedReport(
  report: CompactMatchReportData,
  retired: Record<string, PlayerNameEntry> = {},
): NamedMatchReport {
  return { report, retired_player_names: retired };
}

export function retiredName(match_name: string): PlayerNameEntry {
  return { match_name, full_name: match_name, team_id: null, team_name: null };
}

export function matchReport(
  scorer = "player-1",
  retired: Record<string, PlayerNameEntry> = {},
): NamedMatchReport {
  const report: CompactMatchReportData = {
    total_minutes: 94,
    events: [
      {
        minute: 14,
        event_type: "Goal",
        side: "Home",
        player_id: scorer,
        secondary_player_id: "provider",
      },
    ],
    home_stats: {
      possession_pct: 62,
      shots: 10,
      shots_on_target: 5,
      fouls: 8,
      corners: 4,
      yellow_cards: 1,
      red_cards: 0,
    },
    away_stats: {
      possession_pct: 38,
      shots: 5,
      shots_on_target: 2,
      fouls: 12,
      corners: 2,
      yellow_cards: 2,
      red_cards: 0,
    },
  };
  return namedReport(report, retired);
}
