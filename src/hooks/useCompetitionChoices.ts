import { useEffect, useMemo, useState } from "react";

import {
  competitionsOnShow,
  getAllCompetitions,
  includingPlayedCompetitions,
} from "../lib/fixtures";
import { type CompetitionsView, fetchCompetitionsView } from "../services/competitionsService";
import type { GameStateData, LeagueData } from "../store/gameStore";

interface CompetitionChoices {
  /** The backend's answer, or null until the first one arrives and after a failure. */
  competitionsView: CompetitionsView | null;
  userTeamId: string | null;
  activeIds: string[];
  /** The competitions the career follows and those of the manager's club. */
  activeCompetitions: LeagueData[];
  /** Those, and every other with a result or a final table to read. */
  selectableCompetitions: LeagueData[];
}

/**
 * The competitions Tournaments and Schedule let the player open. The lists and the leagues with a
 * final table come from one answer, which stays on show until the next arrives, so a league does
 * not leave the picker on the day it is renewed. Without an answer they come from `gameState`.
 */
export function useCompetitionChoices(gameState: GameStateData): CompetitionChoices {
  const careerToken = gameState.career_token ?? 0;
  const [read, setRead] = useState<{ token: number; view: CompetitionsView } | null>(null);
  const competitionsView = read?.token === careerToken ? read.view : null;

  const currentDate = gameState.clock?.current_date;
  // An agent can take a job for the player, or end the season, on the day a page is open.
  const managedClubId = gameState.manager.team_id;
  const seasons = useMemo(
    () =>
      getAllCompetitions(gameState)
        .map(({ id, season }) => `${id} ${season}`)
        .join("|"),
    [gameState.competitions, gameState.league],
  );

  useEffect(() => {
    let cancelled = false;
    fetchCompetitionsView()
      .then((view) => {
        if (!cancelled) setRead({ token: careerToken, view });
      })
      // A failed fetch is not fatal: the pages still render from the world already in memory. The
      // answer from before goes, since it may be for another club.
      // Worth surfacing once the screens have somewhere to show it.
      .catch(() => {
        if (!cancelled) setRead(null);
      });
    return () => {
      cancelled = true;
    };
  }, [currentDate, managedClubId, careerToken, seasons]);

  const userTeamId = competitionsView
    ? competitionsView.manager_team_id
    : gameState.manager.team_id;
  const allCompetitions = competitionsView?.competitions ?? getAllCompetitions(gameState);
  const activeIds =
    competitionsView?.active_competition_ids ?? gameState.active_competition_ids ?? [];
  const activeCompetitions = competitionsOnShow(allCompetitions, activeIds, userTeamId ?? null);
  const selectableCompetitions = includingPlayedCompetitions(
    activeCompetitions,
    allCompetitions,
    competitionsView?.final_table_competition_ids,
  );

  return { competitionsView, userTeamId, activeIds, activeCompetitions, selectableCompetitions };
}
