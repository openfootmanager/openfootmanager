import { describe, expect, it } from "vitest";

import { moveForDrop, type DrawnToken } from "./formationPitchMoves";

/** A keeper, two midfielders side by side and a striker, where a 4-4-2 would draw them. */
const tokens: DrawnToken[] = [
  { id: "gk", x: 50, y: 88, isGoalkeeper: true },
  { id: "m1", x: 40, y: 46, isGoalkeeper: false },
  { id: "m2", x: 60, y: 46, isGoalkeeper: false },
  { id: "st", x: 50, y: 22, isGoalkeeper: false },
];

describe("moveForDrop", () => {
  /**
   * Given a midfielder let go a few points from the striker's token
   * When the drop is read
   * Then it is a swap with the striker: a player let go on a teammate changes places with him.
   */
  it("reads a drop on a teammate as a swap with him", () => {
    expect(moveForDrop("m1", { x: 53, y: 25 }, tokens)).toEqual({
      kind: "swap",
      withPlayerId: "st",
    });
  });

  /**
   * Given two midfielders the manager stood close together, 46 and 54 across, and a striker let
   *       go between them at 52: six points from the first and two from the second, both within
   *       the eight a swap reaches
   * When the drop is read
   * Then it is a swap with the second, the nearer, though the first comes first in the eleven.
   */
  it("swaps with the nearest teammate when two are within reach", () => {
    const closeTogether: DrawnToken[] = [
      { id: "m1", x: 46, y: 46, isGoalkeeper: false },
      { id: "m2", x: 54, y: 46, isGoalkeeper: false },
      { id: "st", x: 50, y: 22, isGoalkeeper: false },
    ];

    expect(moveForDrop("st", { x: 52, y: 46 }, closeTogether)).toEqual({
      kind: "swap",
      withPlayerId: "m2",
    });
  });

  /**
   * Given a midfielder lined up to come off, and a striker let go on his token
   * When the drop is read
   * Then it is no move at all: he is not there to swap with, and the striker is not stood on top
   *      of him either.
   */
  it("reads a drop on a teammate who is coming off as no move", () => {
    const withOneComingOff = tokens.map((token) =>
      token.id === "m2" ? { ...token, isComingOff: true } : token,
    );

    expect(moveForDrop("st", { x: 61, y: 47 }, withOneComingOff)).toBeNull();
  });

  /**
   * Given a midfielder lined up to come off, and a striker let go between him and the other
   *       midfielder, nearer the other one
   * When the drop is read
   * Then it is a swap with the other midfielder: only the nearest teammate decides.
   */
  it("still swaps with a nearer teammate who is staying on", () => {
    const closeTogether: DrawnToken[] = [
      { id: "m1", x: 46, y: 46, isGoalkeeper: false, isComingOff: true },
      { id: "m2", x: 54, y: 46, isGoalkeeper: false },
      { id: "st", x: 50, y: 22, isGoalkeeper: false },
    ];

    expect(moveForDrop("st", { x: 52, y: 46 }, closeTogether)).toEqual({
      kind: "swap",
      withPlayerId: "m2",
    });
  });

  /**
   * Given a midfielder let go on open pitch, 37.4% across the drawing and 31.6% down it
   * When the drop is read
   * Then he is stood at that spot, in whole percent: 68 up the pitch and 37 across.
   */
  it("reads a drop on open pitch as standing the player there", () => {
    expect(moveForDrop("m1", { x: 37.4, y: 31.6 }, tokens)).toEqual({
      kind: "place",
      spot: { depth: 68, lateral: 37 },
    });
  });

  /**
   * Given a midfielder let go a point from where his own token is drawn, nobody else near
   * When the drop is read
   * Then he is stood there: his own token is not a teammate to swap with.
   */
  it("does not read a player's own token as someone to swap with", () => {
    expect(moveForDrop("m1", { x: 41, y: 47 }, tokens)).toEqual({
      kind: "place",
      spot: { depth: 53, lateral: 41 },
    });
  });

  /**
   * Given the goalkeeper let go on open pitch, and then on a midfielder's token
   * When each drop is read
   * Then the first is no move at all (he stands in goal), and the second is a swap.
   */
  it("lets the goalkeeper swap but not stand somewhere else", () => {
    expect(moveForDrop("gk", { x: 20, y: 60 }, tokens)).toBeNull();
    expect(moveForDrop("gk", { x: 40, y: 46 }, tokens)).toEqual({
      kind: "swap",
      withPlayerId: "m1",
    });
  });
});
