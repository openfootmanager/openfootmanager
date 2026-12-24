import { describe, expect, it } from "vitest";

import { formatMarketValue, formatVal } from "./valueFormatting";

describe("market value as the club may see it", () => {
  /**
   * Given a value the club knows
   * When it is formatted
   * Then it is that one figure.
   */
  it.each([null, undefined])("shows one figure when there is no top (%s)", (upTo) => {
    expect(formatMarketValue(2_380_517, upTo)).toBe(formatVal(2_380_517));
  });

  /**
   * Given the range of a player the club does not know
   * When it is formatted
   * Then both ends are shown.
   */
  it("shows both ends of a range", () => {
    expect(formatMarketValue(2_000_000, 3_000_000)).toBe(
      `${formatVal(2_000_000)}–${formatVal(3_000_000)}`,
    );
  });
});
