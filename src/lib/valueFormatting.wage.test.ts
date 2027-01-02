import { afterEach, beforeAll, beforeEach, describe, expect, it } from "vitest";

import i18n, { changeAppLanguage, i18nReady } from "../i18n";
import { useSettingsStore } from "../store/settingsStore";
import { formatWeeklyWage, formatWeeklyWageOrRange } from "./valueFormatting";

const speak = async (language: string) => {
  await changeAppLanguage(language);
  useSettingsStore.setState((state) => ({ settings: { ...state.settings, language } }));
};

describe("formatWeeklyWage", () => {
  beforeAll(async () => {
    await i18nReady;
  });

  // A first assertion must not depend on the machine's own language.
  beforeEach(async () => {
    await speak("en");
  });

  afterEach(async () => {
    await speak("en");
  });

  /**
   * Given a weekly wage on a decision surface
   * When it is shown exactly
   * Then every digit is there and the unit is per week.
   */
  it("shows the exact amount with the per-week unit", () => {
    expect(formatWeeklyWage(12_345)).toBe("€12,345/wk");
  });

  /**
   * Given a weekly wage in an overview tile
   * When it is shown compactly
   * Then it is shortened but still carries the per-week unit.
   */
  it("shortens the amount but keeps the unit when compact", () => {
    expect(formatWeeklyWage(12_345, "compact")).toBe("€12K/wk");
    expect(formatWeeklyWage(1_250_000, "compact")).toBe("€1.3M/wk");
  });

  /**
   * Given a wage the club can only place between 5,500 and 8,000
   * When it is shown
   * Then both ends show, with the unit once
   */
  it("shows a wage range with the unit once", () => {
    expect(formatWeeklyWageOrRange(5_500, 8_000)).toBe("€5,500–€8,000/wk");
  });

  /**
   * Given a wage the club knows, which comes with no top
   * When it is shown
   * Then it is one figure
   */
  it("shows a wage without a top as one figure", () => {
    expect(formatWeeklyWageOrRange(6_500, undefined)).toBe("€6,500/wk");
  });

  /**
   * Given a range whose two ends are the same
   * When it is shown
   * Then the figure shows once
   */
  it("shows a wage range without width as one figure", () => {
    expect(formatWeeklyWageOrRange(500, 500)).toBe("€500/wk");
  });

  /**
   * Given the game is played in German
   * When a wage is shown
   * Then the unit is the German one, from the formatter, not from the caller.
   */
  it("takes the unit from the active language", async () => {
    await speak("de");

    expect(formatWeeklyWage(12_345)).toBe("12.345\u00a0\u20ac/Wo");
    expect(i18n.t("finances.perWeekSuffix")).toBe("/Wo");
  });

  /**
   * Given a language that groups digits with a dot
   * When an exact wage is shown
   * Then the grouping follows the language setting.
   */
  it("groups digits the way the language does", async () => {
    await speak("de");

    expect(formatWeeklyWage(1_234_567)).toContain("1.234.567");
  });

  /**
   * Given a negative amount
   * When shown
   * Then the sign leads the whole figure, before the currency symbol.
   */
  it("puts the sign before the symbol", () => {
    expect(formatWeeklyWage(-500)).toBe("-€500/wk");
  });
});
