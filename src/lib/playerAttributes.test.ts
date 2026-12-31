import { describe, expect, it } from "vitest";

import id from "../i18n/locales/id.json";
import it_ from "../i18n/locales/it.json";
import {
  ATTRIBUTE_GROUPS,
  knownAttributes,
  type PlayerAttribute,
  shortAttributeName,
} from "./playerAttributes";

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

describe("ATTRIBUTE_GROUPS", () => {
  /**
   * Given heading, which strikers and centre backs need as keepers do
   * When the attributes are grouped
   * Then it is with the physical ones, as on a player's profile, and not a keeper's alone.
   */
  it("has aerial ability among the physical attributes", () => {
    const groupOf = (attribute: PlayerAttribute) =>
      ATTRIBUTE_GROUPS.find(({ attrs }) => attrs.includes(attribute))?.labelKey;
    expect(groupOf("aerial")).toBe("common.attrGroups.physical");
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
   * Given Italian, where "Gioco di squadra" and "Gioco aereo" start with the same word
   * When they are cut
   * Then each is named by its last word, which tells them apart.
   */
  it("cuts names that start with the same word to their last one", () => {
    expect(shortAttributeName("teamwork", italian)).toBe("Squ");
    expect(shortAttributeName("aerial", italian)).toBe("Aer");
  });

  /**
   * Given Indonesian, where "Keputusan" and "Kepemimpinan" are single words that start alike
   * When they are cut
   * Then each keeps the letters that tell it from the other.
   */
  it("keeps as many letters as tell two alike words apart", () => {
    const indonesian = (key: string) =>
      id.common.attributes[key.split(".")[2] as keyof typeof id.common.attributes];
    expect(shortAttributeName("decisions", indonesian)).toBe("Kepu");
    expect(shortAttributeName("leadership", indonesian)).toBe("Kepe");
  });

  /** Given a Position column headed "Pos.", then Positioning is not cut to the same letters. */
  it("is not cut to a header the table already has", () => {
    expect(shortAttributeName("positioning", italian, ["Pos."])).toBe("Posi");
  });

  /** Given any language, then no two attributes are cut to the same letters. */
  it("gives every attribute a header of its own", () => {
    const all = ATTRIBUTE_GROUPS.flatMap(({ attrs }) => attrs);
    const locales = import.meta.glob<{ common: { attributes: Record<string, string> } }>(
      "../i18n/locales/*.json",
      { eager: true },
    );
    expect(Object.keys(locales).length).toBeGreaterThan(1);
    for (const { common } of Object.values(locales)) {
      const name = (key: string) => common.attributes[key.split(".")[2]];
      const short = all.map((one) => shortAttributeName(one, name).toLowerCase());
      expect(new Set(short).size).toBe(all.length);
    }
  });
});
