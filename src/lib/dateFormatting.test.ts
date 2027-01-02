import { afterEach, describe, expect, it, vi } from "vitest";

import { SUPPORTED_LANGUAGES, type SupportedLanguageCode } from "../i18n";
import {
  formatDate,
  formatDateFull,
  formatDateShort,
  formatDateTime,
  getLocale,
  isIsoDay,
} from "./dateFormatting";

describe("isIsoDay", () => {
  /**
   * Given real days, leap day among them, and text that is a year, no real day, loosely written, a
   *       moment or nothing
   * When each is checked
   * Then only a real day written YYYY-MM-DD passes.
   */
  it("takes a real day written YYYY-MM-DD and nothing else", () => {
    for (const day of ["1990-05-17", "2024-02-29"]) expect(isIsoDay(day), day).toBe(true);
    for (const text of [
      ...["1990", "2025-02-30", "2025-02-29", "1990-13-45", "1990-5-7", "05/17/1990"],
      ...["1990-05-17T00:00:00Z", " 1990-05-17", "garbage", ""],
    ]) {
      expect(isIsoDay(text), text).toBe(false);
    }
  });
});

describe("getLocale", () => {
  // Every code in SUPPORTED_LANGUAGES, with its expected tag written out. The
  // type on LANG_LOCALE catches a *missing* language; only this catches a wrong
  // tag, which is the failure that actually reached users — the map was keyed on
  // `zh` where the registry says `zh-CN`, and the raw-code fallback hid it.
  const EXPECTED_TAGS: Record<SupportedLanguageCode, string> = {
    en: "en-GB",
    es: "es-ES",
    pt: "pt-BR",
    "pt-BR": "pt-BR",
    fr: "fr-FR",
    de: "de-DE",
    it: "it-IT",
    ru: "ru-RU",
    "zh-CN": "zh-CN",
    cs: "cs-CZ",
    tr: "tr-TR",
    id: "id-ID",
  };

  it("maps every language the game ships", () => {
    for (const { code } of SUPPORTED_LANGUAGES) {
      expect(getLocale(code), `${code} resolves to the wrong tag`).toBe(EXPECTED_TAGS[code]);
    }
  });

  it("covers the registry exactly, so a new language cannot slip past this test", () => {
    expect(Object.keys(EXPECTED_TAGS).sort()).toEqual(
      SUPPORTED_LANGUAGES.map((language) => language.code).sort(),
    );
  });

  it("returns input for unknown codes", () => {
    expect(getLocale("ja")).toBe("ja");
  });

  it("returns the English tag for undefined", () => {
    expect(getLocale(undefined)).toBe("en-GB");
  });
});

describe("English dates read day-month-year", () => {
  /**
   * Given a day, in English (the maintainer's ruling: English dates are day-month-year everywhere)
   * When it is written in full, in the long form with a weekday, in the short form, and with the
   *      options the profile passes
   * Then the day comes before the month in each, as on the design boards
   */
  it("puts the day before the month in every English form", () => {
    expect(formatDate("2028-06-30", "en")).toBe("30 June 2028");
    expect(
      formatDate("2028-06-30", "en", { day: "numeric", month: "short", year: "numeric" }),
    ).toBe("30 Jun 2028");
    expect(formatDateShort("2028-06-30", "en")).toBe("30 Jun");
    expect(formatDateFull("2028-06-30", "en")).toMatch(/^Friday,? 30 June 2028$/);
  });

  /** Given no language, then the same English order: the fallback and the language agree. */
  it("writes a day with no language the same way", () => {
    expect(formatDate("2028-06-30")).toBe("30 June 2028");
  });

  /** Given other languages, then their orders are left as they were. */
  it("leaves the other languages' orders alone", () => {
    expect(formatDate("2028-06-30", "de")).toBe("30. Juni 2028");
    expect(formatDate("2028-06-30", "es")).toBe("30 de junio de 2028");
    expect(formatDate("2028-06-30", "pt-BR")).toBe("30 de junho de 2028");
  });
});

describe("formatDateTime", () => {
  afterEach(() => {
    vi.unstubAllEnvs();
  });

  /**
   * Given a moment, in a time zone the test pins
   * When it is written for an English reader
   * Then the day comes before the month, and the time of day is kept
   */
  it("keeps the time of day", () => {
    vi.stubEnv("TZ", "UTC");

    expect(formatDateTime("2099-03-01T18:05:00+00:00", "en")).toMatch(/^1 March 2099.*18:05$/);
  });

  /**
   * Given a moment with seconds and a caller that needs them
   * When it is written for an English reader
   * Then the seconds are kept too
   */
  it("keeps seconds when asked", () => {
    vi.stubEnv("TZ", "UTC");

    expect(formatDateTime("2099-03-01T18:05:07+00:00", "en", true)).toMatch(
      /^1 March 2099.*18:05:07$/,
    );
  });

  /**
   * Given a moment written in another time zone's offset
   * When it is written for a reader in UTC
   * Then it is that reader's clock time, not the offset's
   */
  it("writes the moment in the reader's time zone", () => {
    vi.stubEnv("TZ", "UTC");

    expect(formatDateTime("2099-03-01T20:05:00+02:00", "en")).toMatch(/^1 March 2099.*18:05$/);
  });

  /**
   * Given text that is not a moment
   * When it is formatted
   * Then it comes back unchanged, as formatDate does
   */
  it("returns text that is not a moment as it is", () => {
    expect(formatDateTime("not a time", "en")).toBe("not a time");
  });
});
