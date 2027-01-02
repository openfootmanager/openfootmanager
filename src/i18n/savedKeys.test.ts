import { createInstance } from "i18next";
import { describe, expect, it } from "vitest";

import { LOCALE_FILES, type LocaleTree } from "./i18nTestHelpers";
import { V020_SAVED_KEYS } from "./savedKeys.v020";

/**
 * The saved keys a locale has no text for. i18next is asked, as the game asks it: it also finds a
 * key written with a dot inside its last part ("body0.noScorers"), which a walk by dots does not.
 */
async function keysWithoutText(
  savedKeys: readonly string[],
  locale: LocaleTree,
): Promise<string[]> {
  const translations = createInstance();
  await translations.init({ lng: "en", resources: { en: { translation: locale } } });
  return savedKeys.filter(
    (key) => typeof translations.getResource("en", "translation", key) !== "string",
  );
}

describe("text keys saved in old careers (#1892)", () => {
  /**
   * Given every text key v0.2.0 saved in careers
   * When each is looked up in en.json, which every other language is held to
   * Then it still has its text, and one that was removed is named.
   */
  it("still have their text", async () => {
    expect(
      await keysWithoutText(V020_SAVED_KEYS, LOCALE_FILES.en),
      "Careers from v0.2.0 hold these keys and no text of their own. Put them back in every language.",
    ).toEqual([]);
  });

  /**
   * Given a saved key that was removed, and one turned into a group of keys
   * When the saved keys are checked
   * Then both are named, and the keys that have their text are not.
   */
  it("are named when their text is gone", async () => {
    const locale = { letter: { kept: "Text", "dotted.part": "Text", grouped: { one: "Text" } } };
    const saved = ["letter.kept", "letter.dotted.part", "letter.removed", "letter.grouped"];

    expect(await keysWithoutText(saved, locale)).toEqual(["letter.removed", "letter.grouped"]);
  });
});
