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

  // Given a package with English and a language the game does not ship, in any order
  // When its translations are applied
  // Then English players read the English text
  it.each([
    [["da", "en"], "en"],
    [["en", "da"], "en"],
    [["da", "en-us"], "en-us"],
    [["en-us", "da"], "en-us"],
  ])("does not show an unsupported language as English: %j", (locales, shown) => {
    applyExtraTranslations(Object.fromEntries(locales.map((code) => [code, cup(code)])));

    expect(englishCup()).toBe(shown);
  });

  // Given a package only in a language the game does not ship
  // When its translations are applied
  // Then English has no text from it, so the competition's stored name is shown
  it("has no English text for a package only in an unsupported language", () => {
    applyExtraTranslations({ da: cup("da") });

    expect(englishCup()).toBeUndefined();
  });
});
