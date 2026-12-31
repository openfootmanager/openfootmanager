import { invoke } from "@tauri-apps/api/core";
import type { LeagueData } from "../store/gameStore";

/** The reads that send the career token, so an answer about another career is refused. */
export const CAREER_SCOPED_READ_COMMANDS = [
  "get_followed_division",
  // No screen reads it yet: the awards tab will.
  "get_league_season_awards",
  "get_match_report",
] as const;

export function getFollowedDivision(careerToken: number): Promise<LeagueData | null> {
  return invoke(CAREER_SCOPED_READ_COMMANDS[0], { careerToken });
}
