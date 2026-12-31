import { beforeEach, describe, expect, it } from "vitest";

import { PLAYERS_OPENING_QUERY } from "../components/players/playersOpeningQuery";
import { useGameStore } from "./gameStore";
import { heldPlayersQuery, holdPlayersQuery } from "./heldPlayersQueries";
import type { GameStateData } from "./types";

const RICCI = { ...PLAYERS_OPENING_QUERY, search: "ricci" };
const career = (career_token: number, revision = 0) =>
  ({
    career_token,
    revision,
    manager: { team_id: null },
    teams: [],
    players: [],
    staff: [],
  }) as unknown as GameStateData;

describe("the player lists' held queries", () => {
  beforeEach(() => {
    const game = useGameStore.getState();
    game.clearGame();
    game.setGameActive(true, "Jane Doe");
    game.setGameState(career(1));
    holdPlayersQuery("players", RICCI);
  });

  /**
   * Given a search kept in a career
   * When the same career moves on, as it does when a day passes or a match ends
   * Then the search is still there.
   */
  it("outlast the changes of the career they were asked in", () => {
    useGameStore.getState().setGameState(career(1, 1));
    expect(heldPlayersQuery("players")).toEqual(RICCI);
  });

  /**
   * Given a search kept in a career
   * When that career is left, or another takes its place
   * Then nothing is kept for either list, even once the new career has a search of its own.
   */
  it.each([
    ["the career is closed", () => useGameStore.getState().clearGame()],
    ["a save is loaded", () => useGameStore.getState().setGameActive(true, "John Doe")],
    ["another career arrives", () => useGameStore.getState().setGameState(career(2))],
  ])("are dropped when %s", (_, change) => {
    change();
    expect(heldPlayersQuery("players")).toBeUndefined();
    holdPlayersQuery("scouting", RICCI);
    expect(heldPlayersQuery("players")).toBeUndefined();
  });
});
