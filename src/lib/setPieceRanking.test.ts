import { describe, expect, it } from "vitest";

import { inRankedOrder } from "./setPieceRanking";

const players = [
  { id: "keeper", name: "Ana" },
  { id: "back", name: "Bea" },
  { id: "striker", name: "Cleo" },
];

describe("inRankedOrder", () => {
  /**
   * Given the backend's order for penalties, which has no goalkeeper and names someone who is not
   *       in the list
   * When the players are put in it
   * Then they come in the backend's order with its scores, and only those it ranks.
   */
  it("lists the ranked players in the backend's order", () => {
    const ranking = [
      { player_id: "striker", score: 71 },
      { player_id: "gone", score: 70 },
      { player_id: "back", score: 71 },
    ];

    expect(inRankedOrder(players, ranking)).toEqual([
      { id: "striker", name: "Cleo", score: 71 },
      { id: "back", name: "Bea", score: 71 },
    ]);
  });

  /**
   * Given the backend has not answered
   * When the players are asked for
   * Then they stay in their own order with no score: no ranking is made up here.
   */
  it("keeps the players as they are until the backend answers", () => {
    const listed = inRankedOrder(players, undefined);

    expect(listed.map((player) => player.id)).toEqual(["keeper", "back", "striker"]);
    expect(listed.every((player) => player.score === null)).toBe(true);
  });
});
