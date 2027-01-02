import { useEffect, useMemo, useState } from "react";

import {
  nameTopScorers,
  type TopScorerEntry,
} from "../components/tournaments/TournamentsTab.helpers";
import { resultsKey } from "../lib/fixtures";
import { type FinalTableData, fetchFinalTable } from "../services/competitionsService";
import type { GameStateData, LeagueData } from "../store/gameStore";
import { type KnowledgeAnswer, useKnowledgeAnswer } from "./useKnowledgeAnswer";

interface FinalTable {
  /** The league as its last season ended. In a split season, the half that ended last. */
  league: LeagueData;
  newSeasonStartsOn: string;
  /** That season's leading scorers, the best first. */
  topScorers: TopScorerEntry[];
}

/** An answer that is not there yet, or that failed and can be asked for again. */
export type PendingAnswer = Exclude<KnowledgeAnswer<unknown>, { status: "answered" }>;

interface FinalTableOnShow {
  /** Null when the league shows its own table: the backend decides (`final_table_on_show`). */
  finalTable: FinalTable | null;
  /** What to show in the table's place when the league's own is the empty one of a new season. */
  pending: PendingAnswer | null;
}

/**
 * Last season's final table of `league`. `finalTableIds` are the leagues that have one, when the
 * page knows them. A day that passes keeps the table on show until the next answer: taking it away
 * would close an open match report and lose the reader's place.
 */
export function useFinalTable(
  gameState: GameStateData,
  league: LeagueData | null,
  finalTableIds: string[] | undefined,
): FinalTableOnShow {
  const subject = [gameState.career_token ?? 0, league?.id, league?.season].join("|");
  // Every league's results, not this one's alone: the other half of a split season can start it.
  const results = useMemo(() => resultsKey(gameState), [gameState.competitions, gameState.league]);
  const [last, setLast] = useState<{ subject: string; table: FinalTableData | null } | null>(null);
  const answer = useKnowledgeAnswer(
    `final table|${subject}|${gameState.clock?.current_date}|${results}`,
    async () => (league ? await fetchFinalTable(league.id) : null),
  );
  // Only an answer that was shown is kept: one that arrives after the day it was asked for is not.
  const shown = answer.status === "answered" ? answer.value : undefined;
  useEffect(() => {
    if (shown !== undefined) setLast({ subject, table: shown });
  }, [shown, subject]);

  if (answer.status === "answered") return { finalTable: shownAs(answer.value), pending: null };
  if (answer.status === "loading" && last?.subject === subject) {
    return { finalTable: shownAs(last.table), pending: null };
  }
  const isEmptyForNow =
    league !== null && (finalTableIds?.includes(league.id) ?? isTableOfZeros(league));
  return { finalTable: null, pending: isEmptyForNow ? answer : null };
}

function isTableOfZeros({ standings }: LeagueData): boolean {
  return standings.length > 0 && standings.every((row) => row.played === 0);
}

function shownAs(table: FinalTableData | null): FinalTable | null {
  return (
    table && {
      league: { ...table.competition, zones: table.zones },
      newSeasonStartsOn: table.new_season_starts_on,
      topScorers: nameTopScorers(table.top_scorers, table.player_names),
    }
  );
}
