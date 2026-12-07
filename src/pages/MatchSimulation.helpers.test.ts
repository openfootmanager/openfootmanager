import { describe, expect, it } from "vitest";

import { stageForPhase } from "./MatchSimulation.helpers";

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
