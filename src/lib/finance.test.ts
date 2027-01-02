import { describe, expect, it } from "vitest";

import { weeklyWageAmount, runwayLabel } from "./finance";

describe("finance helpers", () => {
  it("treats stored wages as weekly commitments", () => {
    expect(weeklyWageAmount(5_000)).toBe(5_000);
  });
});

describe("runwayLabel", () => {
  // A translator that shows which key and which numbers it was given.
  const t = (key: string, options?: Record<string, string | number>) =>
    `${key}${options ? JSON.stringify(options) : ""}`;

  /**
   * Given a club whose cash-flow is positive (no finite runway)
   * When the runway is worded
   * Then it is stable, whether the backend sent null or nothing.
   */
  it("calls a runway with no end stable", () => {
    expect(runwayLabel(t, null)).toBe("finances.runwayStable");
    expect(runwayLabel(t, undefined)).toBe("finances.runwayStable");
  });

  /**
   * Given a runway of two years or less
   * When it is worded
   * Then it stays a count of weeks (the unit the backend counts in).
   */
  it.each([0, 1, 42, 52, 104])("keeps %i weeks as weeks", (weeks) => {
    expect(runwayLabel(t, weeks)).toBe(`finances.runwayWeeks{"count":${weeks}}`);
  });

  /**
   * Given a runway longer than two years
   * When it is worded
   * Then it reads in whole years and months (a week is a twelfth of a year over 52), and a count of
   *      months that rounds up to a full year carries into the years.
   */
  it.each([
    [105, 2, 0],
    [130, 2, 6],
    [155, 3, 0],
    [923, 17, 9],
  ])("words %i weeks as %i years and %i months", (weeks, years, months) => {
    expect(runwayLabel(t, weeks)).toBe(`finances.runwayYears{"years":${years},"months":${months}}`);
  });
});
