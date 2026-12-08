import { describe, expect, it } from "vitest";

import {
  drawnPoint,
  nudgedSpot,
  pointOfSpot,
  spotAtPointer,
  spotOfPoint,
  tokenPlaceStyle,
} from "./TacticsPitch.helpers";

/** A drawing 400 wide and 500 tall whose top-left corner is at (100, 50) on the screen. */
const BOX = { left: 100, top: 50, width: 400, height: 500 };

describe("pointOfSpot and spotOfPoint", () => {
  /**
   * Given a spot 30% up the pitch from the team's own goal and 20% in from the left touchline
   * When the drawing is asked where to show it
   * Then it is 20% from the left and 70% from the top: the team attacks up the screen, so its own
   *      goal is at the bottom.
   */
  it("draws a spot with the team's own goal at the bottom", () => {
    expect(pointOfSpot({ depth: 30, lateral: 20 })).toEqual({ x: 20, y: 70 });
  });

  /**
   * Given a point of the drawing 62.5% from the left and 46.4% from the top
   * When it is read as a spot
   * Then the spot is in whole percent, 54 up the pitch and 63 across: what the backend stores.
   */
  it("reads a drawn point back as a spot in whole percent", () => {
    expect(spotOfPoint({ x: 62.5, y: 46.4 })).toEqual({ depth: 54, lateral: 63 });
  });
});

describe("spotAtPointer", () => {
  /**
   * Given the pointer a quarter of the way across the drawing and a fifth of the way down it
   * When the spot under it is read
   * Then it is 25 across and 80 up the pitch.
   */
  it("reads the spot under the pointer from the drawing's box", () => {
    expect(spotAtPointer(BOX, 200, 150)).toEqual({ depth: 80, lateral: 25 });
  });

  /**
   * Given the pointer dragged past the drawing's edges (above and left of it, then below and right)
   * When the spot under it is read
   * Then it is kept on the pitch, at the corner nearest the pointer.
   */
  it("keeps a pointer dragged past the edges on the pitch", () => {
    expect(spotAtPointer(BOX, 20, 0)).toEqual({ depth: 100, lateral: 0 });
    expect(spotAtPointer(BOX, 900, 900)).toEqual({ depth: 0, lateral: 100 });
  });

  /**
   * Given a drawing that has not been laid out (its box has no size)
   * When the spot under the pointer is read
   * Then there is none: a spot cannot be read from a box with no size.
   */
  it("reads no spot from a drawing that has no size", () => {
    expect(spotAtPointer({ left: 0, top: 0, width: 0, height: 0 }, 10, 10)).toBeNull();
  });
});

describe("nudgedSpot", () => {
  const spot = { depth: 50, lateral: 50 };

  /**
   * Given a lifted slot in the middle of the pitch
   * When each arrow key is pressed
   * Then Up carries it two points toward the opponent's goal, Down two back, Left and Right two
   *      toward that touchline.
   */
  it("carries a spot two points the way the arrow points", () => {
    expect(nudgedSpot(spot, "ArrowUp")).toEqual({ depth: 52, lateral: 50 });
    expect(nudgedSpot(spot, "ArrowDown")).toEqual({ depth: 48, lateral: 50 });
    expect(nudgedSpot(spot, "ArrowLeft")).toEqual({ depth: 50, lateral: 48 });
    expect(nudgedSpot(spot, "ArrowRight")).toEqual({ depth: 50, lateral: 52 });
  });

  /**
   * Given a spot one point from the far end and one from the left touchline
   * When Up and then Left are pressed
   * Then it stops at the end and at the touchline: the keys cannot carry it off the pitch.
   */
  it("stops a spot at the edges of the pitch", () => {
    expect(nudgedSpot({ depth: 99, lateral: 1 }, "ArrowUp")).toEqual({ depth: 100, lateral: 1 });
    expect(nudgedSpot({ depth: 99, lateral: 1 }, "ArrowLeft")).toEqual({ depth: 99, lateral: 0 });
  });

  /**
   * Given a lifted slot
   * When a key that is not an arrow is pressed
   * Then there is no move to make.
   */
  it("makes no move for a key that is not an arrow", () => {
    expect(nudgedSpot(spot, "a")).toBeNull();
  });
});

describe("tokenPlaceStyle", () => {
  /**
   * Given a slot stood on the team's own goal line, 40% across: the bottom edge of the drawing,
   *       and a token that reaches 3.25rem to each side of its centre and 3rem above and below
   * When the place its token is drawn at is styled
   * Then the place is that point, held the token's reach inside every edge of the drawing, so the
   *      whole token is drawn on the pitch; the point itself is carried unchanged.
   */
  it("holds a token's centre its own reach inside the drawing's edges", () => {
    expect(tokenPlaceStyle({ x: 40, y: 100 }, { x: 3.25, y: 3 })).toEqual({
      "--token-x": "40%",
      "--token-y": "100%",
      "--token-reach-x": "3.25rem",
      "--token-reach-y": "3rem",
      left: "clamp(var(--token-reach-x), var(--token-x), calc(100% - var(--token-reach-x)))",
      top: "clamp(var(--token-reach-y), var(--token-y), calc(100% - var(--token-reach-y)))",
    });
  });
});

describe("drawnPoint", () => {
  /**
   * Given a drawing 400 wide and 500 tall on a screen whose rem is 16 pixels, and a token that
   *       reaches 1.5rem each way: 24 pixels, 6% of the width and 4.8% of the height
   * When a token stood in the bottom right corner, and one in the middle, are asked where they
   *      are really drawn
   * Then the first is held its reach inside both edges (94% across, 95.2% down) and the second
   *      is where its spot says: the same hold the style applies, worked out in percent.
   */
  it("works out where a token held inside the edges is really drawn", () => {
    const reach = { x: 1.5, y: 1.5 };

    expect(drawnPoint({ x: 100, y: 100 }, reach, BOX, 16)).toEqual({ x: 94, y: 95.2 });
    expect(drawnPoint({ x: 50, y: 50 }, reach, BOX, 16)).toEqual({ x: 50, y: 50 });
    expect(drawnPoint({ x: 0, y: 0 }, reach, BOX, 16)).toEqual({ x: 6, y: 4.8 });
  });
});
