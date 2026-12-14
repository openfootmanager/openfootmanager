import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { MatchSnapshot } from "../types";
import { confirmChanges } from "./confirmChanges";
import type { StagedPlan } from "./stagedChanges";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const mockedInvoke = vi.mocked(invoke);
const snapshot = (made: number) => ({ home_subs_made: made }) as unknown as MatchSnapshot;
const sent = () =>
  mockedInvoke.mock.calls.map(([, args]) => (args as { command: unknown }).command);

const PLAN: StagedPlan = [
  { kind: "swap", offId: "a", onId: "x" },
  { kind: "role", playerId: "b", role: "Stopper" },
  { kind: "swap", offId: "c", onId: "y" },
];

describe("confirmChanges", () => {
  beforeEach(() => {
    mockedInvoke.mockReset();
    vi.spyOn(console, "error").mockImplementation(() => {});
  });

  /**
   * Given a plan of a swap, a role and a swap
   * When it is confirmed and the engine takes every change
   * Then the engine hears them in the order they were staged, the screen hears each snapshot, and
   *      the outcome says all three went through with nothing left staged.
   */
  it("sends the changes in the order they were staged", async () => {
    mockedInvoke
      .mockResolvedValueOnce(snapshot(1))
      .mockResolvedValueOnce(snapshot(1))
      .mockResolvedValueOnce(snapshot(2));
    const onSnapshot = vi.fn();

    const outcome = await confirmChanges("Home", PLAN, onSnapshot);

    expect(sent()).toEqual([
      { Substitute: { side: "Home", player_off_id: "a", player_on_id: "x" } },
      { ChangePlayerRole: { side: "Home", player_id: "b", role: "Stopper" } },
      { Substitute: { side: "Home", player_off_id: "c", player_on_id: "y" } },
    ]);
    expect(onSnapshot).toHaveBeenCalledTimes(3);
    expect(outcome).toEqual({ appliedCount: 3, total: 3, remaining: [] });
  });

  /**
   * Given the engine refuses the second change of three
   * When the plan is confirmed
   * Then the first stays applied, the third is not attempted, and the outcome says "1 of 3" with
   *      the refused change, its reason, and both it and the third still staged.
   */
  it("stops at the first refusal and keeps the rest staged", async () => {
    mockedInvoke
      .mockResolvedValueOnce(snapshot(1))
      .mockRejectedValueOnce("be.error.liveMatch.playerNotOnPitch");

    const outcome = await confirmChanges("Away", PLAN, vi.fn());

    expect(mockedInvoke).toHaveBeenCalledTimes(2);
    expect(outcome).toEqual({
      appliedCount: 1,
      total: 3,
      remaining: [PLAN[1], PLAN[2]],
      refused: { change: PLAN[1], reason: "be.error.liveMatch.playerNotOnPitch" },
    });
  });

  /**
   * Given an empty plan
   * When it is confirmed
   * Then nothing is sent.
   */
  it("sends nothing for an empty plan", async () => {
    const outcome = await confirmChanges("Home", [], vi.fn());

    expect(mockedInvoke).not.toHaveBeenCalled();
    expect(outcome).toEqual({ appliedCount: 0, total: 0, remaining: [] });
  });

  /**
   * Given the very first change is refused
   * When the plan is confirmed
   * Then nothing was applied and the whole plan is still staged.
   */
  it("keeps the whole plan when the first change is refused", async () => {
    mockedInvoke.mockRejectedValueOnce("be.error.liveMatch.maxSubstitutionsReached");

    const outcome = await confirmChanges("Home", PLAN, vi.fn());

    expect(outcome.appliedCount).toBe(0);
    expect(outcome.remaining).toEqual([...PLAN]);
    expect(outcome.refused?.change).toEqual(PLAN[0]);
  });
});
