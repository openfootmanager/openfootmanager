import { describe, expect, it } from "vitest";

import i18n, { SUPPORTED_LANGUAGES, i18nReady } from "./index";

describe("teamSelect.scope.summary", () => {
  /**
   * Given a career that follows one region and one competition
   * When the dialog sums it up in each language
   * Then each number stands after its label and a colon, so no noun has to agree with it: one
   *      string holds two numbers, and the plural forms can follow only one.
   */
  it.each(SUPPORTED_LANGUAGES.map(({ code }) => code))(
    "agrees with any number in %s",
    async (code) => {
      await i18nReady;
      await i18n.loadLanguages(code);

      const summary = i18n.getFixedT(code)("teamSelect.scope.summary", {
        regions: 1,
        competitions: 1,
      });

      expect(summary).toMatch(/^[^\d]+[:：] ?1 · [^\d]+[:：] ?1$/);
    },
  );
});
