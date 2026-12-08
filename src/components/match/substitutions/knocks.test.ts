import { describe, expect, it } from "vitest";

import type { MatchEvent } from "../types";
import { knockMinutes } from "./knocks";

const event = (event_type: string, minute: number, player_id: string | null): MatchEvent =>
  ({ event_type, minute, player_id }) as MatchEvent;

describe("knockMinutes", () => {
  /**
   * Given injuries to a player of the side, a player of the other side and an unrelated yellow card
   * When the side's knocks are read
   * Then only the side's player appears, with the minute he took the knock.
   */
  it("lists the minute of each knock to the side's own players", () => {
    const events = [
      event("Injury", 63, "mine"),
      event("Injury", 20, "theirs"),
      event("YellowCard", 40, "mine"),
    ];

    expect(knockMinutes(events, new Set(["mine"]))).toEqual({ mine: 63 });
  });

  /**
   * Given a player who took a knock at 20' and another at 70'
   * When the knocks are read
   * Then the later minute stands: it is the one the manager should be told about.
   */
  it("keeps the latest knock of a player", () => {
    const events = [event("Injury", 20, "mine"), event("Injury", 70, "mine")];

    expect(knockMinutes(events, new Set(["mine"]))).toEqual({ mine: 70 });
  });

  /**
   * Given an injury event that names no player
   * When the knocks are read
   * Then it is ignored.
   */
  it("ignores an injury with no player", () => {
    expect(knockMinutes([event("Injury", 10, null)], new Set(["mine"]))).toEqual({});
  });
});
