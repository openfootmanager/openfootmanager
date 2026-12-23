import { describe, expect, it } from "vitest";

import { isManagerNameTooLong } from "./managerName";

describe("isManagerNameTooLong", () => {
  /**
   * Given names of 30 and 31 letters, in an alphabet JavaScript stores as one unit a letter and in
   *       one it stores as two
   * When their length is checked
   * Then 30 fit and 31 do not, in either: `the_name_limit_counts_letters_not_bytes` in Rust.
   */
  it.each(["ж", "𐐀"])("counts the letters of a name written in %s", (letter) => {
    expect(isManagerNameTooLong(letter.repeat(30))).toBe(false);
    expect(isManagerNameTooLong(letter.repeat(31))).toBe(true);
  });

  /**
   * Given a 30-letter name with a space typed before and after it
   * When its length is checked
   * Then it fits, because the name is stored without them.
   */
  it("does not count the spaces around a name", () => {
    expect(isManagerNameTooLong(` ${"a".repeat(30)} `)).toBe(false);
  });
});
