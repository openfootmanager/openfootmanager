import { invoke } from "@tauri-apps/api/core";
import type { NamedMatchReport as GeneratedMatchReport } from "../store/generated/NamedMatchReport";
import type { CompactMatchReportData, FixtureCompetition } from "../store/types";

export interface ScheduleQuery {
  competition_id: string;
}

export interface FixtureResult {
  home_goals: number;
  away_goals: number;
}

export interface FixtureSummary {
  id: string;
  matchday: number;
  date: string;
  home_team_id: string;
  home_team_name: string;
  away_team_id: string;
  away_team_name: string;
  competition: FixtureCompetition;
  competition_id: string;
  /** "Scheduled" | "InProgress" | "Completed" */
  status: string;
  result: FixtureResult | null;
  /** The date the match was first scheduled for, when it has been moved. */
  rescheduled_from?: string | null;
}

export interface MatchdayGroup {
  key: string;
  date: string;
  matchday: number;
  competition: FixtureCompetition;
  is_next_user_match: boolean;
  fixtures: FixtureSummary[];
}

export interface ScheduleSlice {
  competition_id: string;
  competition_name: string;
  today: string;
  past_groups: MatchdayGroup[];
  upcoming_groups: MatchdayGroup[];
  next_user_match_date: string | null;
}

export function fetchSchedule(query: ScheduleQuery): Promise<ScheduleSlice> {
  return invoke<ScheduleSlice>("get_schedule", { query });
}

/** The generated report types an event's side as any string; the screens need the two it can be. */
export interface NamedMatchReport extends Omit<GeneratedMatchReport, "report"> {
  report: CompactMatchReportData;
}

/**
 * One match's statistics and events, with the names of the players in it who have retired. The game
 * in the store holds the reports of the user's own matches only, so a screen that shows another
 * match asks for its report here. Null when the match has none. `careerToken` names the career the
 * screen shows: refused once another has replaced it.
 */
export async function fetchMatchReport(
  careerToken: number,
  competitionId: string,
  fixtureId: string,
): Promise<NamedMatchReport | null> {
  return invoke<NamedMatchReport | null>("get_match_report", {
    careerToken,
    competitionId,
    fixtureId,
  });
}
