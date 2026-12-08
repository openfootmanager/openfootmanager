import { describe, expect, it } from "vitest";

import { LOCALE_FILES, type LocaleTree } from "./i18nTestHelpers";

/**
 * Chinese text spaces itself with full-width punctuation, so an ASCII space after "。" or "，" is
 * a gap in the middle of a line. It happens when a sentence is appended to an existing one with a
 * space between, as English joins them (#1556 review).
 */

/** A full-width punctuation mark followed by an ASCII space. */
const SPACE_AFTER_FULL_WIDTH = /[。，、；：！？）】」』] /u;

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
   * Given a sentence appended after "。" with a space, and the same without one
   * When the check reads each
   * Then it catches the first and passes the second, so a clean locale is not a broken check.
   */
  it("catches a space after full-width punctuation", () => {
    expect(SPACE_AFTER_FULL_WIDTH.test("安装已完成。 重新启动游戏。")).toBe(true);
    expect(SPACE_AFTER_FULL_WIDTH.test("安装已完成。重新启动游戏。")).toBe(false);
    expect(SPACE_AFTER_FULL_WIDTH.test("Version 0.4. Done")).toBe(false);
  });

  /**
   * Given every string in zh-CN.json
   * When the character after a full-width punctuation mark is read
   * Then it is never an ASCII space.
   */
  it("puts no space after full-width punctuation", () => {
    const all = strings(LOCALE_FILES["zh-CN"]);
    const spaced = all.filter(([, value]) => SPACE_AFTER_FULL_WIDTH.test(value));

    expect(all.length).toBeGreaterThan(1000);
    expect(spaced).toEqual([]);
  });
});
