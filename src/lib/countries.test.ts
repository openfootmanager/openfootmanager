import { describe, it, expect } from "vitest";
import {
  countryName,
  allCountries,
  allNationalities,
  isValidCountryCode,
  COUNTRY_PACKS,
  LIBRARY_LOCALE_FOR_LANGUAGE,
  normaliseNationality,
  resolveCountryFlagCode,
} from "./countries";
import { SUPPORTED_LANGUAGES } from "../i18n";

// ---------------------------------------------------------------------------
// resolveCountryFlagCode
// ---------------------------------------------------------------------------

describe("resolveCountryFlagCode", () => {
  it("returns a valid code when an SVG flag is available", () => {
    expect(resolveCountryFlagCode("US")).toBe("US");
    expect(resolveCountryFlagCode("GB")).toBe("GB");
    expect(resolveCountryFlagCode("br")).toBe("BR");
    expect(resolveCountryFlagCode("IE")).toBe("IE");
    expect(resolveCountryFlagCode("ENG")).toBe("GB-ENG");
    expect(resolveCountryFlagCode("SCO")).toBe("GB-SCT");
    expect(resolveCountryFlagCode("WAL")).toBe("GB-WLS");
    expect(resolveCountryFlagCode("NIR")).toBe("GB-NIR");
  });

  it("normalises demonym values before resolving", () => {
    expect(resolveCountryFlagCode("English")).toBe("GB-ENG");
    expect(resolveCountryFlagCode("Brazilian")).toBe("BR");
    expect(resolveCountryFlagCode("Irish")).toBe("IE");
  });

  it("returns null for invalid values", () => {
    expect(resolveCountryFlagCode("")).toBeNull();
    expect(resolveCountryFlagCode("X")).toBeNull();
    expect(resolveCountryFlagCode("USA")).toBeNull();
  });
});

// ---------------------------------------------------------------------------
// countryName
// ---------------------------------------------------------------------------

describe("countryName", () => {
  it("returns English country name by default", () => {
    expect(countryName("GB")).toMatch(/United Kingdom/);
    expect(countryName("US")).toMatch(/United States/);
    expect(countryName("ENG")).toBe("England");
  });

  it("returns localised name for supported locales", () => {
    const nameDe = countryName("FR", "de");
    expect(nameDe).toBe("Frankreich");

    const nameEs = countryName("DE", "es");
    expect(nameEs).toBe("Alemania");

    const nameIt = countryName("DE", "it");
    expect(nameIt).toBe("Germania");

    const nameRu = countryName("DE", "ru");
    expect(nameRu).toBe("Германия");

    const nameZh = countryName("DE", "zh-CN");
    expect(nameZh).toBe("德国");

    const englandEs = countryName("ENG", "es");
    expect(englandEs).toBe("Inglaterra");

    const englandRu = countryName("ENG", "ru");
    expect(englandRu).toBe("Англия");

    const englandZh = countryName("ENG", "zh-CN");
    expect(englandZh).toBe("英格兰");

    const nameCs = countryName("DE", "cs");
    expect(nameCs).toBe("Německo");

    const englandCs = countryName("ENG", "cs");
    expect(englandCs).toBe("Anglie");

    const nameTr = countryName("DE", "tr");
    expect(nameTr).toBe("Almanya");

    const englandTr = countryName("ENG", "tr");
    expect(englandTr).toBe("İngiltere");
  });

  it("falls back to English for unknown locale", () => {
    const name = countryName("IT", "xx");
    expect(name).toMatch(/Italy/);
  });

  it("returns empty string for empty input", () => {
    expect(countryName("")).toBe("");
  });
});

// ---------------------------------------------------------------------------
// allCountries
// ---------------------------------------------------------------------------

describe("allCountries", () => {
  it("returns an array of { code, name } objects", () => {
    const list = allCountries("en");
    expect(list.length).toBeGreaterThan(100);
    expect(list[0]).toHaveProperty("code");
    expect(list[0]).toHaveProperty("name");
  });

  it("is sorted by name", () => {
    const list = allCountries("en");
    for (let i = 1; i < list.length; i++) {
      expect(list[i].name.localeCompare(list[i - 1].name, "en")).toBeGreaterThanOrEqual(0);
    }
  });

  it("contains well-known countries", () => {
    const list = allCountries("en");
    const codes = list.map((c) => c.code);
    expect(codes).toContain("US");
    expect(codes).toContain("GB");
    expect(codes).toContain("BR");
  });

  it("returns Italian country names when requested", () => {
    const list = allCountries("it");
    const germany = list.find((country) => country.code === "DE");

    expect(germany?.name).toBe("Germania");
  });

  it("returns Czech country names when requested", () => {
    const list = allCountries("cs");
    const germany = list.find((country) => country.code === "DE");

    expect(germany?.name).toBe("Německo");
  });

  it("returns Turkish country names when requested", () => {
    const list = allCountries("tr");
    const germany = list.find((country) => country.code === "DE");

    expect(germany?.name).toBe("Almanya");
  });
});

describe("allNationalities", () => {
  it("surfaces football nations and excludes legacy GB from the selectable list", () => {
    const list = allNationalities("en");
    const codes = list.map((country) => country.code);

    expect(codes).toContain("ENG");
    expect(codes).toContain("SCO");
    expect(codes).toContain("WAL");
    expect(codes).toContain("NIR");
    expect(codes).toContain("IE");
    expect(codes).not.toContain("GB");
  });

  it("restricts the list to the allow-list when one is given (#270)", () => {
    // Simulates the backend NATION_CATALOG being the source of truth: only
    // catalog codes are offered, so no selectable nationality can fail import.
    const list = allNationalities("en", ["ENG", "BR", "AM", "GW"]);
    const codes = list.map((country) => country.code);

    expect(codes.sort()).toEqual(["AM", "BR", "ENG", "GW"]);
    // A valid ISO country outside the allow-list must not appear.
    expect(codes).not.toContain("FR");
  });

  it("falls back to the full ISO list when the allow-list is empty or absent", () => {
    const withEmpty = allNationalities("en", []).map((country) => country.code);
    const withNull = allNationalities("en", null).map((country) => country.code);

    expect(withEmpty).toContain("FR");
    expect(withNull).toContain("FR");
  });
});

// ---------------------------------------------------------------------------
// isValidCountryCode
// ---------------------------------------------------------------------------

describe("isValidCountryCode", () => {
  it("returns true for valid alpha-2 codes", () => {
    expect(isValidCountryCode("US")).toBe(true);
    expect(isValidCountryCode("GB")).toBe(true);
    expect(isValidCountryCode("br")).toBe(true); // case-insensitive
    expect(isValidCountryCode("ENG")).toBe(true);
    expect(isValidCountryCode("NIR")).toBe(true);
  });

  it("returns false for invalid codes", () => {
    expect(isValidCountryCode("")).toBe(false);
    expect(isValidCountryCode("X")).toBe(false);
    expect(isValidCountryCode("ZZ")).toBe(false);
    expect(isValidCountryCode("USA")).toBe(false);
  });
});

// ---------------------------------------------------------------------------
// normaliseNationality
// ---------------------------------------------------------------------------

describe("normaliseNationality", () => {
  it("returns alpha-2 code as-is if already valid", () => {
    expect(normaliseNationality("GB")).toBe("GB");
    expect(normaliseNationality("ES")).toBe("ES");
    expect(normaliseNationality("ENG")).toBe("ENG");
  });

  it("converts known demonyms to alpha-2 codes", () => {
    expect(normaliseNationality("English")).toBe("ENG");
    expect(normaliseNationality("Scottish")).toBe("SCO");
    expect(normaliseNationality("Welsh")).toBe("WAL");
    expect(normaliseNationality("Irish")).toBe("IE");
    expect(normaliseNationality("Northern Irish")).toBe("NIR");
    expect(normaliseNationality("Spanish")).toBe("ES");
    expect(normaliseNationality("Brazilian")).toBe("BR");
    expect(normaliseNationality("German")).toBe("DE");
    expect(normaliseNationality("French")).toBe("FR");
  });

  it("converts recognised country names to alpha-2 codes", () => {
    expect(normaliseNationality("Spain")).toBe("ES");
    expect(normaliseNationality("Germany")).toBe("DE");
    expect(normaliseNationality("Italy")).toBe("IT");
    expect(normaliseNationality("Netherlands")).toBe("NL");
  });

  it("returns the original value for unknown demonyms", () => {
    expect(normaliseNationality("Martian")).toBe("Martian");
  });

  /**
   * Given a nationality that happens to be the name of something every object inherits
   * When it is read, checked, named and looked for among the flags
   * Then it is an unknown nationality like any other, and nothing throws.
   */
  it.each(["constructor", "__proto__", "toString", "hasOwnProperty", "valueOf"])(
    "treats %s as an unknown nationality",
    (value) => {
      expect(normaliseNationality(value)).toBe(value);
      expect(isValidCountryCode(normaliseNationality(value))).toBe(false);
      expect(countryName(value)).toBe(value);
      expect(resolveCountryFlagCode(value)).toBeNull();
    },
  );

  it("returns empty string for empty input", () => {
    expect(normaliseNationality("")).toBe("");
  });
});

// ---------------------------------------------------------------------------
// Every shipped language has country names (#614)
// ---------------------------------------------------------------------------

describe("country names in every shipped language", () => {
  const nonEnglish = SUPPORTED_LANGUAGES.map(({ code }) => code).filter((code) => code !== "en");

  /**
   * Given each language the game ships
   * When the name of an ordinary ISO country (Germany) is requested
   * Then it is not the English name — the library pack was found
   */
  it.each(nonEnglish)("translates an ISO country name for %s", (code) => {
    expect(countryName("DE", code)).not.toBe("Germany");
  });

  /**
   * Given each language the game ships
   * When a football-only identity (England, Scotland, Northern Ireland,
   *      Republic of Ireland) is requested
   * Then it is translated into that language
   */
  it.each(nonEnglish)("translates football identities for %s", (code) => {
    // German writes "England" exactly as English does.
    const writtenTheSame = new Set(["de:ENG"]);
    for (const identity of ["ENG", "SCO", "NIR", "IE"]) {
      if (writtenTheSame.has(`${code}:${identity}`)) continue;
      expect(countryName(identity, code), `${identity} in ${code}`).not.toBe(
        countryName(identity, "en"),
      );
    }
  });

  /**
   * Given Indonesian is selected
   * When the nationality list is built
   * Then it is named in Indonesian
   */
  it("lists nationalities in Indonesian", () => {
    const names = allNationalities("id").map(({ name }) => name);
    expect(names).toContain("Inggris");
    expect(names).toContain("Jerman");
  });

  /**
   * Given a Brazilian Portuguese player
   * When country names are requested
   * Then they come from the Portuguese names
   */
  it("serves pt-BR from the Portuguese names", () => {
    expect(countryName("DE", "pt-BR")).toBe(countryName("DE", "pt"));
    expect(countryName("SCO", "pt-BR")).toBe("Escócia");
  });

  /**
   * Given an Indonesian country name from an import
   * When the nationality is normalised
   * Then it resolves to its ISO code
   */
  it("normalises an Indonesian country name from an import", () => {
    expect(normaliseNationality("Jerman")).toBe("DE");
  });

  /**
   * Given every language the game ships
   * When its country-name pack is looked up
   * Then the pack exists and is a pack for exactly that library locale.
   *      (Vitest loads the library's Node entry, which registers every pack,
   *      so a pack dropped from the registry would otherwise go unnoticed.)
   */
  it.each(Object.entries(LIBRARY_LOCALE_FOR_LANGUAGE))(
    "serves %s from a registered pack",
    (_language, libraryLocale) => {
      const pack = (COUNTRY_PACKS as Record<string, { locale: string }>)[libraryLocale];

      expect(pack?.locale).toBe(libraryLocale);
    },
  );
});
