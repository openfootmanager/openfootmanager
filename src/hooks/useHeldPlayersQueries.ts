import { useCallback, useMemo } from "react";

import type { PlayersPageQuery } from "../services/playersService";
import { usePlayersPage } from "./usePlayersPage";

/** The lists of players a profile opens from, and so takes the place of. */
type HeldPlayersList = "players" | "scouting";

/** What each list was last asked: its filters, its sort and its page. */
export type HeldPlayersQueries = Map<HeldPlayersList, PlayersPageQuery>;

/**
 * The player lists' questions, kept by the one owner (the dashboard) so that a visit to a player's
 * profile, which replaces the list, does not lose them. They belong to the career they were asked
 * in: another career starts with none. A list reads its own when it opens and writes it as it
 * changes; nothing is drawn from them, so a change renders nothing here.
 */
export function useHeldPlayersQueries(careerToken: number): HeldPlayersQueries {
  return useMemo(() => new Map(), [careerToken]);
}

/** `usePlayersPage` for a list whose question the dashboard keeps: it opens as it was left. */
export function useHeldPlayersPage(
  list: HeldPlayersList,
  openingQuery: PlayersPageQuery,
  held?: HeldPlayersQueries,
) {
  const keep = useCallback(
    (query: PlayersPageQuery) => {
      held?.set(list, query);
    },
    [held, list],
  );
  return usePlayersPage(held?.get(list) ?? openingQuery, "", keep);
}
