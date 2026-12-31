import { describe, expect, it } from "vitest";

import { partsToOneDecimal } from "./boardPoints";

const total = (parts: readonly number[]) => parts.reduce((sum, part) => sum + part, 0);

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
