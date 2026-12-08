import { describe, expect, it } from "vitest";

import { sideOfClub, stageForPhase } from "./MatchSimulation.helpers";

describe("stageForPhase", () => {
  /**
   * Given a match the backend holds in one of the engine's phases
   * When the match screen opens on it
   * Then it opens at the stage that phase is played or waited out on.
   */
  it.each([
    // Not kicked off: the line-up can still be set.
    ["PreKickOff", "prematch"],
    ["FirstHalf", "first_half"],
    ["HalfTime", "halftime"],
    ["SecondHalf", "second_half"],
    // The live screen plays from the second half through the whistle and the first period of extra
    // time, up to the extra-time break: there is no stage of its own for either.
    ["FullTime", "second_half"],
    ["ExtraTimeFirstHalf", "second_half"],
    ["ExtraTimeHalfTime", "extra_time_halftime"],
    ["ExtraTimeSecondHalf", "extra_time_second_half"],
    // The whistle after extra time: the next step enters the shootout or ends the match.
    ["ExtraTimeEnd", "extra_time_second_half"],
    ["PenaltyShootout", "penalty_shootout"],
    ["Finished", "postmatch"],
  ])("opens a match in %s at %s", (phase, stage) => {
    expect(stageForPhase(phase)).toBe(stage);
  });

  /**
   * Given a phase this screen has no stage for (an engine newer than the screen)
   * When the match screen opens on it
   * Then it opens at the pre-match stage, as it did before it read the phase at all.
   */
  it("opens a phase it does not know at the pre-match stage", () => {
    expect(stageForPhase("VarReview")).toBe("prematch");
  });
});

describe("sideOfClub", () => {
  const match = { home_team: { id: "home1" }, away_team: { id: "away1" } };

  /**
   * Given a match between two clubs
   * When the side of the home club, and then of the away club, is asked for
   * Then each is on the side it plays on.
   */
  it("finds the side a club in the match plays on", () => {
    expect(sideOfClub(match, "home1")).toBe("Home");
    expect(sideOfClub(match, "away1")).toBe("Away");
  });

  /**
   * Given a match between two clubs, and a manager of a third club, and then one with no club
   * When the manager's side of the match is asked for
   * Then there is none: nobody in this match is theirs to manage.
   */
  it("finds no side for a club that is not in the match, or for no club", () => {
    expect(sideOfClub(match, "elsewhere1")).toBeNull();
    expect(sideOfClub(match, null)).toBeNull();
    expect(sideOfClub(match, undefined)).toBeNull();
  });
});
