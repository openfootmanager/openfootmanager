import { describe, expect, it } from "vitest";

import de from "../i18n/locales/de.json";
import it_ from "../i18n/locales/it.json";
import { ATTRIBUTE_GROUPS, knownAttributes, shortAttributeName } from "./playerAttributes";

describe("knownAttributes", () => {
  /**
   * Given names from a settings file, with one no attribute has any more and one twice
   * When they are read
   * Then the known ones are left, once each and in the screens' order.
   */
  it("keeps the attributes it knows, once each, in the screens' order", () => {
    expect(knownAttributes(["reflexes", "removed_attribute", "pace", "pace"])).toEqual([
      "pace",
      "reflexes",
    ]);
  });
});

describe("shortAttributeName", () => {
  const italian = (key: string) =>
    it_.common.attributes[key.split(".")[2] as keyof typeof it_.common.attributes];

  /** Given a name whose first letters no other attribute has, then three letters name it. */
  it("cuts a name to three letters", () => {
    expect(shortAttributeName("dribbling", italian)).toBe("Dri");
  });

  /**
   * Given Italian, where two attributes start with "Gioco"
   * When they are cut
   * Then each keeps the letters that tell it from the other.
   */
  it("keeps as many letters as tell two alike names apart", () => {
    expect(shortAttributeName("teamwork", italian)).toBe("Gioco d");
    expect(shortAttributeName("aerial", italian)).toBe("Gioco a");
  });

  /** Given a Position column headed "Pos.", then Positioning is not cut to the same letters. */
  it("is not cut to a header the table already has", () => {
    expect(shortAttributeName("positioning", italian, ["Pos."])).toBe("Posi");
  });

  /** Given any language, then no two attributes are cut to the same letters. */
  it("gives every attribute a header of its own", () => {
    const german = (key: string) =>
      de.common.attributes[key.split(".")[2] as keyof typeof de.common.attributes];
    const all = ATTRIBUTE_GROUPS.flatMap(({ attrs }) => attrs);
    expect(new Set(all.map((one) => shortAttributeName(one, german))).size).toBe(all.length);
  });
});
