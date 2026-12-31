import { useCallback } from "react";

import type { PlayersPageQuery } from "../services/playersService";
import {
  type HeldPlayersList,
  heldPlayersQuery,
  holdPlayersQuery,
} from "../store/heldPlayersQueries";
import { usePlayersPage } from "./usePlayersPage";

/**
 * `usePlayersPage` for a list that opens as it was left in this career. A player's profile,
 * Settings and a match each take the list's place, and the manager comes back to it.
 */
export function useHeldPlayersPage(list: HeldPlayersList, openingQuery: PlayersPageQuery) {
  const keep = useCallback((query: PlayersPageQuery) => holdPlayersQuery(list, query), [list]);
  return usePlayersPage(heldPlayersQuery(list) ?? openingQuery, "", keep);
}
