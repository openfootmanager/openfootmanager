import type { PlayersPageQuery } from "../services/playersService";
import { useGameStore } from "./gameStore";

/** The lists of players a profile opens from, and so takes the place of. */
export type HeldPlayersList = "players" | "scouting";

/** What each list was last asked, and the career (`careerEpoch`) it was asked in. */
let held: {
  careerEpoch: number;
  queries: Partial<Record<HeldPlayersList, PlayersPageQuery>>;
} = { careerEpoch: 0, queries: {} };

/**
 * The query a list was left with in the career now open: its filters, its sort and its page.
 *
 * It lives outside the dashboard, which goes away with its route when Settings or a match opens,
 * and outside the game store's state, as nothing is drawn from it: whatever reads that whole store
 * would be drawn again at every letter of a search.
 */
export function heldPlayersQuery(list: HeldPlayersList): PlayersPageQuery | undefined {
  return held.careerEpoch === useGameStore.getState().careerEpoch ? held.queries[list] : undefined;
}

/** Keeps `query` for `list`, and drops what was kept in another career. */
export function holdPlayersQuery(list: HeldPlayersList, query: PlayersPageQuery): void {
  const { careerEpoch } = useGameStore.getState();
  const queries = held.careerEpoch === careerEpoch ? held.queries : {};
  held = { careerEpoch, queries: { ...queries, [list]: query } };
}
