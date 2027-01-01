import { invoke } from "@tauri-apps/api/core";
import type { FinalTableView } from "../store/generated/FinalTableView";
import type { PlayerNameEntry } from "../store/generated/PlayerNameEntry";
import type { TopScorer } from "../store/generated/TopScorer";
import type { LeagueData, SeasonAwardsData, WorldCupChampionData } from "../store/types";

export type { PlayerNameEntry };

export interface CompetitionsView {
  competitions: LeagueData[];
  team_names: Record<string, string>;
  national_team_names: Record<string, string>;
  national_team_name_keys: Record<string, string>;
  player_names: Record<string, PlayerNameEntry>;
  /** Each competition's leading scorers by competition id, in the order to show them. */
  top_scorers: Record<string, TopScorer[]>;
  world_cup_champions: WorldCupChampionData[];
  manager_team_id: string | null;
  user_competition_id: string | null;
  followed_competition_ids: string[];
  /** The leagues `fetchFinalTable` has an answer for today. */
  final_table_competition_ids: string[];
}

/** The generated league types a report event's side as any string; the screens need the two it can be. */
export interface FinalTableData extends Omit<FinalTableView, "competition"> {
  competition: LeagueData;
}

export async function fetchCompetitionsView(): Promise<CompetitionsView> {
  return invoke<CompetitionsView>("get_competitions_view", { query: {} });
}

/**
 * A league's final table, from the day its season ended until its new one has a result. Null when
 * the league shows its own table.
 */
export async function fetchFinalTable(competitionId: string): Promise<FinalTableData | null> {
  return invoke<FinalTableData | null>("get_final_table", { competitionId });
}

export async function fetchSeasonAwards(): Promise<SeasonAwardsData> {
  return invoke<SeasonAwardsData>("get_season_awards");
}
