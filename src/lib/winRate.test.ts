import { expect, it } from "vitest";
import { careerWinRate, formatWinRate } from "./winRate";

/** Given a new manager, when either career card opens, then the rate is a dash. */
it("shows a dash before the first match", () => {
  expect(careerWinRate({ wins: 0, matches_managed: 0 })).toBe("\u2014");
});

/** Given a defeat, when the record is shown, then the rate is zero. */
it("shows zero percent after a defeat", () => {
  expect(careerWinRate({ wins: 0, matches_managed: 1 })).toBe("0%");
});

/** Given two wins in three, when the record is shown, then the rate rounds up. */
it("rounds the career percentage to the nearest whole number", () => {
  expect(careerWinRate({ wins: 2, matches_managed: 3 })).toBe("67%");
});

/** Given an unplayed award, when the table asks for decimals, then the rate is still missing. */
it("keeps a missing table rate separate from zero", () => {
  expect(formatWinRate(null, "decimal")).toBe("\u2014");
});

/** Given a news item without a percentage, when opened, then no percent sign follows the dash. */
it("shows a bare dash for a missing news rate", () => {
  expect(formatWinRate(undefined)).toBe("\u2014");
});

/** Given a recorded zero, when news is reopened, then zero still carries its percent sign. */
it("keeps a zero from a news item", () => {
  expect(formatWinRate("0")).toBe("0%");
});
