import { describe, expect, it } from "vitest";

import { squadColumnsToFold } from "./squadColumnFolding";

describe("squadColumnsToFold", () => {
  const chosen = ["pace", "passing", "vision"] as const;

  /** Given room for every column, then none folds. */
  it("folds nothing in a wide table", () => {
    expect([...squadColumnsToFold(chosen, 100)]).toEqual([]);
  });

  /** Given room for the attributes but not for all, then the columns not chosen go first. */
  it("folds the columns the user did not choose before the chosen ones", () => {
    expect([...squadColumnsToFold(chosen, 62)]).toEqual(["traits", "contract"]);
  });

  /** Given room for one attribute, then the last ones fold and the first stays. */
  it("folds the chosen attributes from the last one back", () => {
    expect([...squadColumnsToFold(chosen, 48)]).toEqual([
      "traits",
      "contract",
      "morale",
      "age",
      "vision",
      "passing",
    ]);
  });

  /** Given the minimum window, then every attribute folds. */
  it("folds every attribute in the narrowest table", () => {
    const folded = squadColumnsToFold(chosen, 40);
    expect(chosen.every((attribute) => folded.has(attribute))).toBe(true);
  });
});
