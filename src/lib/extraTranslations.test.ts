import { afterEach, describe, expect, it } from "vitest";

import i18n from "../i18n";
import { applyExtraTranslations } from "./extraTranslations";

const cup = (name: string) => ({ myPack: { cup: name } });
const englishCup = () => i18n.getResource("en", "pkgTranslations", "myPack.cup");

describe("applyExtraTranslations", () => {
  afterEach(() => applyExtraTranslations(undefined));

  // Given a package with plain English and two regional ones, in any order
  // When its translations are applied
  // Then the plain one is shown, as the agent tools read it
  it.each([[["en", "en-gb", "en-us"]], [["en-us", "en-gb", "en"]]])(
    "shows plain English over a regional one: %j",
    (locales) => {
      applyExtraTranslations(Object.fromEntries(locales.map((code) => [code, cup(code)])));

      expect(englishCup()).toBe("en");
    },
  );

  // Given a package with two regional Englishes and no plain one, in either order
  // When its translations are applied
  // Then the first by code is shown, whatever order they came in
  it.each([[["en-gb", "en-us"]], [["en-us", "en-gb"]]])(
    "picks one regional English whatever the order: %j",
    (locales) => {
      applyExtraTranslations(Object.fromEntries(locales.map((code) => [code, cup(code)])));

      expect(englishCup()).toBe("en-gb");
    },
  );
});
