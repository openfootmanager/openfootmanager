import { useEffect, useMemo, useState } from "react";

import {
  competitionsOnShow,
  getAllCompetitions,
  includingPlayedCompetitions,
  resultsKey,
} from "../lib/fixtures";
import { type CompetitionsView, fetchCompetitionsView } from "../services/competitionsService";
import type { GameStateData, LeagueData } from "../store/gameStore";

interface CompetitionChoices {
  /** The backend's answer, or null until the first one arrives and after a failure. */
  competitionsView: CompetitionsView | null;
  userTeamId: string | null;
  followedIds: string[];
  /** The competitions the career follows and those of the manager's club. */
  shownCompetitions: LeagueData[];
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
  // An agent can take a job for the player, end a season or play matches on the day a page is open.
  const managedClubId = gameState.manager.team_id;
  const results = useMemo(() => resultsKey(gameState), [gameState.competitions, gameState.league]);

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
  }, [currentDate, managedClubId, careerToken, results]);

  const userTeamId = competitionsView
    ? competitionsView.manager_team_id
    : gameState.manager.team_id;
  const allCompetitions = competitionsView?.competitions ?? getAllCompetitions(gameState);
  const followedIds =
    competitionsView?.followed_competition_ids ?? gameState.followed_competition_ids ?? [];
  const shownCompetitions = competitionsOnShow(allCompetitions, followedIds, userTeamId ?? null);
  const selectableCompetitions = includingPlayedCompetitions(
    shownCompetitions,
    allCompetitions,
    competitionsView?.final_table_competition_ids,
  );

  return { competitionsView, userTeamId, followedIds, shownCompetitions, selectableCompetitions };
}
