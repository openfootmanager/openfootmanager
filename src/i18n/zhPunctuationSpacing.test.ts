import { describe, expect, it } from "vitest";

import { LOCALE_FILES, type LocaleTree } from "./i18nTestHelpers";

/**
 * Chinese text spaces itself with full-width punctuation, so an ASCII space after "。" or "，" is
 * a gap in the middle of a line. It happens when a sentence is appended to an existing one with a
 * space between, as English joins them (#1556 review).
 */

/** Every string in a locale file, by its dotted key. */
function strings(tree: LocaleTree, prefix = ""): [string, string][] {
  return Object.entries(tree).flatMap(([key, value]) => {
    const path = prefix ? `${prefix}.${key}` : key;
    return typeof value === "string"
      ? [[path, value] as [string, string]]
      : strings(value as LocaleTree, path);
  });
}

describe("Chinese punctuation spacing", () => {
  /**
   * Given every string in zh-CN.json
   * When the character after a full-width punctuation mark is read
   * Then it is never an ASCII space.
   */
  it("puts no space after full-width punctuation", () => {
    const spaced = strings(LOCALE_FILES["zh-CN"]).filter(([, value]) =>
      /[。，、；：！？）】」』] /u.test(value),
    );

    expect(spaced).toEqual([]);
  });
});
