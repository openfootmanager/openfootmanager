import { describe, expect, it } from "vitest";

import { saveProgress } from "./SavesList.helpers";

const format = (_key: string, options: { date: string; day: number }) =>
  `${options.date} · Day ${options.day}`;

describe("saveProgress", () => {
  /**
   * Given in-game dates of 15 August 2026 in a career started 1 July 2026
   * When the progress is worked out
   * Then it is the formatted date at day 45
   */
  it("counts the days since the career started", () => {
    expect(
      saveProgress({ game_date: "2026-08-15", start_date: "2026-07-01" }, "en", format),
    ).toMatch(/2026 · Day 45$/);
  });

  /**
   * Given a career that started today
   * When the progress is worked out
   * Then it is day 0, not no progress at all
   */
  it("is day zero on the career's first day", () => {
    expect(
      saveProgress({ game_date: "2026-07-01", start_date: "2026-07-01" }, "en", format),
    ).toMatch(/Day 0$/);
  });

  /**
   * Given a save carrying neither in-game date
   * When the progress is worked out
   * Then there is none: the row shows no progress line
   */
  it.each([
    [{}, "neither date"],
    [{ game_date: "2026-08-15" }, "only the current date"],
    [{ start_date: "2026-07-01" }, "only the start date"],
    [{ game_date: null, start_date: null }, "null dates"],
  ])("is null when %s is carried", (dates, _label) => {
    expect(saveProgress(dates, "en", format)).toBeNull();
  });

  /**
   * Given a date that is not a date
   * When the progress is worked out
   * Then there is none, rather than a NaN day count
   */
  it.each([
    [{ game_date: "not-a-date", start_date: "2026-07-01" }],
    [{ game_date: "2026-08-15", start_date: "not-a-date" }],
  ])("is null for an unparseable date: %j", (dates) => {
    expect(saveProgress(dates, "en", format)).toBeNull();
  });

  /**
   * Given an in-game date before the career's start date (a corrupted pair)
   * When the progress is worked out
   * Then there is none, rather than a negative day count
   */
  it("is null when the career day would be negative", () => {
    expect(
      saveProgress({ game_date: "2026-06-30", start_date: "2026-07-01" }, "en", format),
    ).toBeNull();
  });
});
