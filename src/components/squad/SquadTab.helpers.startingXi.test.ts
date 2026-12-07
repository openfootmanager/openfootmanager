import { describe, expect, it } from "vitest";

import { EMPTY_XI_SLOT, type LineupPositions, startingXiIdsOf } from "./SquadTab.helpers";

const idsFrom = (prefix: string, count: number): string[] =>
  Array.from({ length: count }, (_, index) => `${prefix}${index}`);

const poolOf = (ids: string[]): Array<{ id: string }> => ids.map((id) => ({ id }));

/** A lineup the backend answered with: `ids` are its eleven, slot by slot. */
const lineupOf = (formation: string, ids: string[]): LineupPositions => ({
  formation,
  slot_positions: [],
  eleven: ids.map((player_id) => ({ player_id })),
});

describe("startingXiIdsOf", () => {
  /**
   * Given the backend has answered for the club's formation with an eleven that is not the saved one
   * When the starting eleven is asked for
   * Then it is the backend's eleven, slot by slot: nobody is picked a second time here.
   */
  it("is the backend's eleven once it has answered for this formation", () => {
    const fielded = idsFrom("f", 11);
    const saved = idsFrom("s", 11);
    const pool = poolOf([...fielded, ...saved]);

    expect(startingXiIdsOf(lineupOf("4-4-2", fielded), "4-4-2", saved, pool)).toEqual(fielded);
  });

  /**
   * Given a lineup that is still the one for the previous formation
   * When the starting eleven is asked for the new one
   * Then the saved eleven is shown, not the old formation's players.
   */
  it("is the saved eleven while the lineup on screen is for another formation", () => {
    const saved = idsFrom("s", 11);
    const pool = poolOf([...saved, ...idsFrom("f", 11)]);

    expect(startingXiIdsOf(lineupOf("4-3-3", idsFrom("f", 11)), "4-4-2", saved, pool)).toEqual(
      saved,
    );
  });

  /**
   * Given no lineup yet, and three saved players in a pool of eighteen
   * When the starting eleven is asked for
   * Then exactly the three saved players are drawn, in their saved order: the other eight are not
   *      filled in here, the backend's answer will.
   */
  it("fills nothing before the backend has answered", () => {
    const saved = ["p2", "p0", "p1"];
    const pool = poolOf(idsFrom("p", 18));

    expect(startingXiIdsOf(null, "4-4-2", saved, pool)).toEqual(saved);
    expect(startingXiIdsOf(undefined, "4-4-2", saved, pool)).toEqual(saved);
  });

  /**
   * Given a saved eleven naming a player who has left the pool
   * When the starting eleven is asked for before the backend has answered
   * Then his slot is empty and nobody takes it: every later starter keeps the slot he was saved in.
   */
  it("leaves the slot of a saved player who is no longer in the pool empty", () => {
    const saved = [...idsFrom("p", 5), "gone", ...idsFrom("q", 5)];
    const pool = poolOf([...idsFrom("p", 5), ...idsFrom("q", 5)]);

    expect(startingXiIdsOf(null, "4-4-2", saved, pool)).toEqual([
      ...idsFrom("p", 5),
      EMPTY_XI_SLOT,
      ...idsFrom("q", 5),
    ]);
  });

  /**
   * Given a saved eleven of a keeper, a defender and a forward, the keeper gone from the pool
   * When the starting eleven is asked for before the backend has answered
   * Then the defender is still in the second slot and the forward in the third, with the keeper's
   *      slot empty: nobody is shifted into goal.
   */
  it("keeps every later starter in his own slot when the keeper has left", () => {
    const pool = poolOf(["defender", "forward"]);

    expect(startingXiIdsOf(null, "4-4-2", ["keeper", "defender", "forward"], pool)).toEqual([
      EMPTY_XI_SLOT,
      "defender",
      "forward",
    ]);
  });

  /**
   * Given a saved eleven that names one player twice
   * When the starting eleven is asked for before the backend has answered
   * Then he is drawn in his first slot only, and the second slot is empty.
   */
  it("draws a player once, though the saved eleven names him twice", () => {
    const pool = poolOf(idsFrom("p", 12));

    expect(startingXiIdsOf(null, "4-4-2", ["p0", "p1", "p0", "p2"], pool)).toEqual([
      "p0",
      "p1",
      EMPTY_XI_SLOT,
      "p2",
    ]);
  });

  /**
   * Given a saved list longer than an eleven
   * When the starting eleven is asked for before the backend has answered
   * Then only the first eleven are drawn.
   */
  it("never draws more than eleven", () => {
    const saved = idsFrom("p", 14);

    expect(startingXiIdsOf(null, "4-4-2", saved, poolOf(saved))).toEqual(saved.slice(0, 11));
  });

  /**
   * Given a lineup that names nobody (a club with no players)
   * When the starting eleven is asked for
   * Then the saved eleven stands in, as before an answer.
   */
  it("falls back to the saved eleven when the lineup names nobody", () => {
    const saved = idsFrom("s", 4);

    expect(startingXiIdsOf(lineupOf("4-4-2", []), "4-4-2", saved, poolOf(saved))).toEqual(saved);
  });
});
