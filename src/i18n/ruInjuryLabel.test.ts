import { describe, expect, it } from "vitest";

import { LOCALE_FILES } from "./i18nTestHelpers";

type Injured = {
  match: { eventTypes: { Injury: string } };
  inbox: { categories: { Injury: string } };
};
const ru = LOCALE_FILES.ru as unknown as Injured;

describe("Russian injury label", () => {
  /**
   * Given the name of an injury in a match (the event, and the badge of a player off injured)
   * When it is read beside the inbox category for the same thing
   * Then both say "Травма", the football word, and not "Рана", a wound.
   */
  it("is the football word in the match as it is in the inbox", () => {
    expect(ru.match.eventTypes.Injury).toBe("Травма");
    expect(ru.inbox.categories.Injury).toBe("Травма");
  });
});
