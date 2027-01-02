import type { CompetitionSeasonPhase } from "../store/generated/CompetitionSeasonPhase";
import type { TeamSelectionRatings } from "../store/generated/TeamSelectionRatings";
export type { TeamSelectionRatings } from "../store/generated/TeamSelectionRatings";
export type { ClubSquadRatings } from "../store/generated/ClubSquadRatings";
import { invoke } from "@tauri-apps/api/core";

export const UNGROUPED_LEAGUE_ID = "__ungrouped";

export interface TeamsDirectoryQuery {
  search: string | null;
}

export interface TeamCardColors {
  primary: string;
  secondary: string;
}

export interface TeamCardMedia {
  logo: string | null;
}

export interface TeamCardTeam {
  id: string;
  name: string;
  short_name: string;
  city: string;
  country: string;
  colors: TeamCardColors;
  formation: string;
  play_style: string;
  founded_year: number;
  reputation: number;
  media: TeamCardMedia;
}

export interface TeamStanding {
  played: number;
  won: number;
  drawn: number;
  lost: number;
  goals_for: number;
  goals_against: number;
  points: number;
}

/** Who manages a club, as its card names him. */
export interface TeamCardManager {
  id: string;
  name: string;
}

export interface TeamCard {
  team: TeamCardTeam;
  roster_size: number;
  /**
   * Club OVR (`club_rating`). Null for a club outside the manager's division (the club does not
   * know that squad) and for a club that cannot field eleven.
   */
  club_ovr: number | null;
  total_value: number;
  /** The top of the range when the club does not know the whole squad; null when exact. */
  total_value_to: number | null;
  league_pos: number;
  standing: TeamStanding | null;
  /** The club's last five results as "W", "D" or "L", oldest first. Results are public. */
  form: string[];
  /** Null for a club without a manager. */
  manager: TeamCardManager | null;
}

export interface LeagueGroup {
  id: string;
  name: string;
  name_key?: string | null;
  country_id?: string | null;
  division_tier?: number | null;
  division_phase?: CompetitionSeasonPhase | null;
  teams: TeamCard[];
}

export interface RegionGroup {
  id: string;
  leagues: LeagueGroup[];
  team_count: number;
}

export interface TeamsDirectory {
  regions: RegionGroup[];
}

export function fetchTeamsDirectory(query: TeamsDirectoryQuery): Promise<TeamsDirectory> {
  return invoke<TeamsDirectory>("get_teams_directory", { query });
}

export function fetchTeamSelectionRatings(): Promise<TeamSelectionRatings> {
  return invoke<TeamSelectionRatings>("get_team_selection_ratings");
}

/** One club's card, as the directory shows it; null for an id no club has. */
export function fetchTeamCard(teamId: string): Promise<TeamCard | null> {
  return invoke<TeamCard | null>("get_team_card", { teamId });
}
