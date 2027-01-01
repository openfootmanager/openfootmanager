import { describe, expect, it } from "vitest";

import type { PlayerData } from "../../store/gameStore";
import { createPlayer } from "../../test-utils/factories";
import { sortSquadRoster } from "./SquadRosterView.sort";
import {
  DEFAULT_SQUAD_LIST_SORT_STATE,
  nextSquadSort,
  type SquadListSortState,
} from "./SquadRosterView.state";

/** Positions in the order the pitch reads them: keeper, defence, midfield, attack. */
const POSITION_RANK: Record<string, number> = {
  Goalkeeper: 0,
  Defender: 1,
  Midfielder: 2,
  Forward: 3,
};

const player = (id: string, overrides: Partial<PlayerData> = {}): PlayerData =>
  createPlayer({
    id,
    match_name: id,
    full_name: id,
    position: "Midfielder",
    natural_position: "Midfielder",
    date_of_birth: "1998-01-01",
    ...overrides,
  });

function sorted(
  players: PlayerData[],
  key: Parameters<typeof sortSquadRoster>[1]["sortKey"],
  sortDir: "asc" | "desc",
  starters: string[] = [],
): string[] {
  return sortSquadRoster(
    players,
    { sortKey: key, sortDir },
    {
      isStarter: (candidate) => starters.includes(candidate.id),
      positionRankOf: (position) => POSITION_RANK[position] ?? 99,
    },
    "en",
  ).map((candidate) => candidate.id);
}

describe("sortSquadRoster", () => {
  /**
   * Given three players, one with no shirt number
   * When the roster is sorted by number, up and then down
   * Then the numbers run in order both ways and the player with none is last both times, not
   *      first going down.
   */
  it("puts a player with no shirt number last in both directions", () => {
    const players = [
      player("seven", { jersey_number: 7 }),
      player("none", { jersey_number: null }),
      player("two", { jersey_number: 2 }),
    ];
    expect(sorted(players, "jersey", "asc")).toEqual(["two", "seven", "none"]);
    expect(sorted(players, "jersey", "desc")).toEqual(["seven", "two", "none"]);
  });

  /**
   * Given three players, one with no contract end
   * When the roster is sorted by contract, up and then down
   * Then the end dates run in order both ways, and the player with none is last both times.
   */
  it("puts a player with no contract end last in both directions", () => {
    const players = [
      player("late", { contract_end: "2030-06-30" }),
      player("none", { contract_end: null }),
      player("soon", { contract_end: "2027-06-30" }),
    ];
    expect(sorted(players, "contract", "asc")).toEqual(["soon", "late", "none"]);
    expect(sorted(players, "contract", "desc")).toEqual(["late", "soon", "none"]);
  });

  /**
   * Given two players of the same morale, "first" listed before "second", and a third higher
   * When the roster is sorted by morale, up and then down
   * Then "first" stays ahead of "second" both ways: a tie keeps the roster's order, where reversing
   *      a sorted list would swap them.
   */
  it("keeps tied players in the roster's order in both directions", () => {
    const players = [
      player("first", { morale: 70 }),
      player("second", { morale: 70 }),
      player("high", { morale: 90 }),
    ];
    expect(sorted(players, "morale", "asc")).toEqual(["first", "second", "high"]);
    expect(sorted(players, "morale", "desc")).toEqual(["high", "first", "second"]);
  });

  /**
   * Given three players whose ages run against their birth dates
   * When the roster is sorted by age, up and then down
   * Then the order is that of the ages the backend sent
   */
  it("sorts by the age the backend sends", () => {
    const players = [
      player("thirty", { age: 30, date_of_birth: "2005-01-01" }),
      player("eighteen", { age: 18, date_of_birth: "1990-01-01" }),
      player("twenty-four", { age: 24, date_of_birth: "1999-01-01" }),
    ];
    expect(sorted(players, "age", "asc")).toEqual(["eighteen", "twenty-four", "thirty"]);
    expect(sorted(players, "age", "desc")).toEqual(["thirty", "twenty-four", "eighteen"]);
  });

  /**
   * Given a starting forward, two starting defenders of 60 and 80, and a bench keeper
   * When the roster is sorted by position (the default view)
   * Then the starters come first; among them the defence comes before the attack, and the stronger
   *      defender before the weaker; then the bench.
   */
  it("orders by position as XI first, then position order, then rating high to low", () => {
    const players = [
      player("bench-keeper", { position: "Goalkeeper", natural_position: "Goalkeeper", ovr: 90 }),
      player("forward", { position: "Forward", natural_position: "Forward", ovr: 75 }),
      player("weak-defender", { position: "Defender", natural_position: "Defender", ovr: 60 }),
      player("strong-defender", { position: "Defender", natural_position: "Defender", ovr: 80 }),
    ];
    const starters = ["forward", "weak-defender", "strong-defender"];
    expect(sorted(players, "pos", "asc", starters)).toEqual([
      "strong-defender",
      "weak-defender",
      "forward",
      "bench-keeper",
    ]);
  });

  /**
   * Given fast players of 85 and a slower one, with different dribbling
   * When the roster is sorted by dribbling, then by pace, then by pace the other way round
   * Then the fastest come first with the best dribblers ahead among them, and still so among the
   *      equally fast when the slowest come first.
   */
  it("leaves players level in a column in the order of the column sorted by before", () => {
    const withSkills = (id: string, pace: number, dribbling: number) =>
      player(id, { attributes: { ...player(id).attributes, pace, dribbling } });
    const players = [
      withSkills("fast-poor", 85, 40),
      withSkills("slow-best", 60, 90),
      withSkills("fast-good", 85, 80),
    ];
    const order = (sort: SquadListSortState) =>
      sortSquadRoster(players, sort, { isStarter: () => false, positionRankOf: () => 0 }, "en").map(
        ({ id }) => id,
      );

    const byPace = nextSquadSort(nextSquadSort(DEFAULT_SQUAD_LIST_SORT_STATE, "dribbling"), "pace");
    expect(order(byPace)).toEqual(["fast-good", "fast-poor", "slow-best"]);
    expect(order(nextSquadSort(byPace, "pace"))).toEqual(["slow-best", "fast-good", "fast-poor"]);
  });
});
