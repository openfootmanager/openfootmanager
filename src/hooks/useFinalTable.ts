import { fetchFinalTable } from "../services/competitionsService";
import type { GameStateData, LeagueData } from "../store/gameStore";
import type { PlayerNameEntry } from "../store/generated/PlayerNameEntry";
import { answeredOr, useKnowledgeAnswer } from "./useKnowledgeAnswer";

interface FinalTable {
  /** The league as its last season ended. In a split season, the half that ended last. */
  league: LeagueData;
  newSeasonStartsOn: string | null;
  playerNames: Record<string, PlayerNameEntry>;
}

/**
 * Last season's final table of a league, or null when the league shows its own: the backend
 * decides which (`ofm_core::end_of_season::final_table_on_show`). Null too while it loads and after
 * a failure, so the page shows the league as it is.
 */
export function useFinalTable(
  gameState: GameStateData,
  competitionId: string | undefined,
): FinalTable | null {
  const question = [gameState.career_token ?? 0, competitionId, gameState.clock?.current_date];
  const answer = useKnowledgeAnswer(`final table|${question.join("|")}`, async () =>
    competitionId === undefined ? null : fetchFinalTable(competitionId),
  );
  const table = answeredOr(answer, null);
  return (
    table && {
      league: { ...table.competition, zones: table.zones },
      newSeasonStartsOn: table.new_season_starts_on,
      playerNames: table.player_names,
    }
  );
}
