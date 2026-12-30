import { describe, expect, it } from "vitest";

/**
 * Where a decision is made the amount is exact (#300): `formatVal` rounds to a thousand or a tenth
 * of a million, and "€6K -> €6K" hid a €173 rise in a wage bill. The valueFormatting policy is
 * "exact on the surfaces where a decision is made, compact in tiles and list columns"; these tests
 * keep the first half from eroding by one more import.
 */

const decisionModals = import.meta.glob(
  [
    "../components/transfers/*Modal.tsx",
    "../components/playerProfile/*Modal*.tsx",
    "!../**/*.test.tsx",
  ],
  { query: "?raw", import: "default", eager: true },
) as Record<string, string>;

const everySource = import.meta.glob(
  ["../**/*.{ts,tsx}", "!../**/*.test.{ts,tsx}", "!../**/generated/**"],
  { query: "?raw", import: "default", eager: true },
) as Record<string, string>;

describe("decision surfaces write money exactly", () => {
  /**
   * Given the transfer, loan, contract and renewal dialogs
   * When their source is read
   * Then there are some (the glob matches), and none of them formats an amount with formatVal.
   */
  it("never format an amount with the compact formatter", () => {
    const files = Object.keys(decisionModals);
    const compact = files.filter((file) => /\bformatVal\b/.test(decisionModals[file]));

    expect(files.length).toBeGreaterThan(5);
    expect(compact).toEqual([]);
  });

  /**
   * Given the whole app
   * When the sources are read for the runway wording
   * Then only `runwayLabel` asks for finances.runwayWeeks or finances.runwayYears: a screen that
   *      words it by itself shows 923 weeks beside another that says 17 yr 9 mo.
   */
  it("word the cash runway in one place", () => {
    const wordsItItself = Object.keys(everySource).filter(
      (file) =>
        // `runwayLabel` itself (this folder's key is "./finance.ts"), and the fixtures that stand in
        // for a translator in tests.
        file !== "./finance.ts" &&
        !/testFixtures|test-utils/.test(file) &&
        /finances\.runway(Weeks|Years)/.test(everySource[file]),
    );

    expect(wordsItItself).toEqual([]);
  });
});
