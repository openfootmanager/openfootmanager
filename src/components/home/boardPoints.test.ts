import { describe, expect, it } from "vitest";

import { partsToOneDecimal, pointsToReach } from "./boardPoints";

const total = (parts: readonly number[]) => parts.reduce((sum, part) => sum + part, 0);

describe("pointsToReach", () => {
  /**
   * Given a line just above one point, which one point does not reach
   * When it is put to one decimal
   * Then it reads 1.1, not the 1 the club already has
   */
  it("rounds a line up, so a point short of it stays short of it", () => {
    expect(pointsToReach(1.0077)).toBe(1.1);
  });

  /**
   * Given lines already at one decimal, some of which are not exact in floating point
   * When they are put to one decimal
   * Then they stay as they are
   */
  it("keeps a line already at one decimal", () => {
    for (const line of [1.1, 2.3, 4.1, 26.4, 27.8, 30]) {
      expect(pointsToReach(line)).toBeCloseTo(line, 9);
    }
  });

  /**
   * Given a hard opening match whose line falls below nothing earned
   * When it is put to one decimal
   * Then it is nothing: no club has fewer points than none
   */
  it("never asks for less than nothing", () => {
    expect(pointsToReach(-0.3)).toBe(0);
    expect(Object.is(pointsToReach(-0.04), 0)).toBe(true);
  });
});

describe("partsToOneDecimal", () => {
  /**
   * Given a squad worth 52.4073 points, +1.14 and -0.38 of ambition and a margin of -5.1673, which
   *       make 48 but read 47.9 once each is rounded by itself
   * When they are put to one decimal together
   * Then they still make 48, each within a tenth of its own value
   */
  it("keeps parts that are not whole tenths adding up to their total", () => {
    const parts = [52.4073, 1.14, -0.38, -5.1673];

    const shown = partsToOneDecimal(parts);

    expect(total(shown)).toBeCloseTo(48, 9);
    shown.forEach((value, index) => {
      expect(Math.abs(value - parts[index])).toBeLessThan(0.1);
      expect(Number(value.toFixed(1))).toBe(value);
    });
  });

  /**
   * Given parts already at one decimal, and one worth nothing
   * When they are put to one decimal together
   * Then none of them moves
   */
  it("leaves parts already at one decimal, and nothing, as they are", () => {
    expect(partsToOneDecimal([54.5, 0, 1.5, -0.5, 1.1, -5.1])).toEqual([
      54.5, 0, 1.5, -0.5, 1.1, -5.1,
    ]);
  });
});
