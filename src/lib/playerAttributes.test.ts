import { describe, expect, it } from "vitest";

import id from "../i18n/locales/id.json";
import it_ from "../i18n/locales/it.json";
import { createPlayer } from "../test-utils/factories";
import {
  ATTRIBUTE_GROUPS,
  knownAttributes,
  type PlayerAttribute,
  attributeHeaders,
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
  /** Given a player, when grouping the attributes, then each appears exactly once. */
  it("includes every player attribute once", () => {
    const grouped = ATTRIBUTE_GROUPS.flatMap(({ attrs }) => attrs);
    expect(grouped.sort()).toEqual(Object.keys(createPlayer().attributes).sort());
  });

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

describe("attributeHeaders", () => {
  const italian = (key: string) =>
    it_.common.attributes[key.split(".")[2] as keyof typeof it_.common.attributes];

  /** Given a name whose first letters no other attribute has, then three letters name it. */
  it("cuts a name to three letters", () => {
    expect(attributeHeaders(italian).dribbling.header).toBe("Dri");
  });

  /**
   * Given Italian, where "Gioco di squadra" and "Gioco aereo" start with the same word
   * When they are cut
   * Then each is named by its last word, which tells them apart.
   */
  it("cuts names that start with the same word to their last one", () => {
    expect(attributeHeaders(italian).teamwork.header).toBe("Squ");
    expect(attributeHeaders(italian).aerial.header).toBe("Aer");
  });

  /**
   * Given Indonesian, where "Keputusan" and "Kepemimpinan" are single words that start alike
   * When they are cut
   * Then each keeps the letters that tell it from the other.
   */
  it("keeps as many letters as tell two alike words apart", () => {
    const indonesian = (key: string) =>
      id.common.attributes[key.split(".")[2] as keyof typeof id.common.attributes];
    expect(attributeHeaders(indonesian).decisions.header).toBe("Kepu");
    expect(attributeHeaders(indonesian).leadership.header).toBe("Kepe");
  });

  /** Given a Position column headed "Pos.", then Positioning is not cut to the same letters. */
  it("is not cut to a header the table already has", () => {
    expect(attributeHeaders(italian, ["Pos."]).positioning.header).toBe("Posi");
  });
});
