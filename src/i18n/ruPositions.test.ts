import { describe, expect, it } from "vitest";

import { LOCALE_FILES } from "./i18nTestHelpers";

/**
 * The Russian position labels (#1497). `localeCoverage` already stops a locale copying its English
 * text, but it lets through what INTENTIONAL_SAME names for every locale, which is how "LWB" and
 * "RW" stayed Latin in `ru`, beside labels that were whole wrong words ("ФУНТ", "ЯВЛЯЮСЬ"). These
 * tests state what a Russian abbreviation has to be, so a machine translation cannot come back.
 */

type Labels = Record<string, string>;
const ru = LOCALE_FILES.ru as unknown as { common: { posAbbr: Labels; positions: Labels } };
const abbreviations = Object.entries(ru.common.posAbbr);
const names = Object.entries(ru.common.positions);

/** English abbreviations are at most three letters; the Tactics table has no room for more (#1498). */
const LONGEST_ABBREVIATION = 3;

describe("Russian position abbreviations", () => {
  /**
   * Given every position abbreviation in ru.json
   * When the letters are read
   * Then each is Cyrillic capitals only: no Latin letter (an untranslated "LWB") and no lowercase
   *      ("вперед").
   */
  it("are capital Cyrillic letters", () => {
    const wrong = abbreviations.filter(([, value]) => !/^[А-ЯЁ]+$/u.test(value));

    expect(wrong).toEqual([]);
  });

  /**
   * Given the same set
   * When their lengths are read
   * Then none is longer than an English one, so the Tactics table does not grow ("СРЕДНИЙ" and
   *      "ЯВЛЯЮСЬ" were seven and eight letters).
   */
  it("are no longer than the English ones", () => {
    const tooLong = abbreviations.filter(([, value]) => [...value].length > LONGEST_ABBREVIATION);

    expect(tooLong).toEqual([]);
  });

  /**
   * Given the set
   * When two positions share an abbreviation
   * Then the test names them: a list that shows "ПЗ" for a right back and a midfielder cannot be
   *      read.
   */
  it("tell every position apart", () => {
    const byLabel = new Map<string, string[]>();
    for (const [position, value] of abbreviations) {
      byLabel.set(value, [...(byLabel.get(value) ?? []), position]);
    }
    const shared = [...byLabel].filter(([, positions]) => positions.length > 1);

    expect(shared).toEqual([]);
  });

  /**
   * Given the standard Russian abbreviations of the positions (Rambler Sport's table, which the
   *       football guides betnbet.ru and footbolno.ru agree with: ВР, ЦЗ, ПЗ and ЛЗ, ПФЗ and ЛФЗ,
   *       ЦОП, ЦП, ЦАП, ПП and ЛП, ПВ and ЛВ, ФРВ), and for the four groups the names' own
   *       truncations (ЗАЩитник, ПолуЗАЩитник, НАПадающий), which no guide abbreviates
   * When the full set is read
   * Then it is exactly that set, so a change of one label is a decision made on purpose.
   */
  it("are the standard Russian ones", () => {
    expect(ru.common.posAbbr).toEqual({
      Goalkeeper: "ВР",
      Defender: "ЗАЩ",
      Midfielder: "ПЗЩ",
      Forward: "НАП",
      RightBack: "ПЗ",
      CenterBack: "ЦЗ",
      LeftBack: "ЛЗ",
      RightWingBack: "ПФЗ",
      LeftWingBack: "ЛФЗ",
      DefensiveMidfielder: "ЦОП",
      CentralMidfielder: "ЦП",
      AttackingMidfielder: "ЦАП",
      RightMidfielder: "ПП",
      LeftMidfielder: "ЛП",
      RightWinger: "ПВ",
      LeftWinger: "ЛВ",
      Striker: "ФРВ",
    });
  });
});

describe("Russian position names", () => {
  /**
   * Given the position names in ru.json
   * When two positions read the same
   * Then the test names them: the generic forward and the striker were both "Нападающий", so the
   *      pickers listed one position twice.
   */
  it("tell every position apart", () => {
    const byName = new Map<string, string[]>();
    for (const [position, value] of names) {
      byName.set(value, [...(byName.get(value) ?? []), position]);
    }
    const shared = [...byName].filter(([, positions]) => positions.length > 1);

    expect(shared).toEqual([]);
  });
});
