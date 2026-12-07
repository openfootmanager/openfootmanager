import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";

import {
  applyTacticPreset,
  getSquad,
  getTacticsBlueprintStatus,
  setPlayerSquadRole,
  setSlotPosition,
  setSlotSpot,
} from "./squadService";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

const mockedInvoke = vi.mocked(invoke);

describe("squadService", () => {
  beforeEach(() => {
    mockedInvoke.mockReset();
  });

  /**
   * Given the backend's blueprint status
   * When it is asked with no play style, and then with HighPress
   * Then the first call names no style (the team's own) and the second names HighPress.
   */
  it("asks about the team's own style's blueprint, or about a given style's", async () => {
    mockedInvoke.mockResolvedValue({ modified: true });

    await getTacticsBlueprintStatus();
    await getTacticsBlueprintStatus("HighPress");

    expect(mockedInvoke).toHaveBeenNthCalledWith(1, "get_tactics_blueprint_status", undefined);
    expect(mockedInvoke).toHaveBeenNthCalledWith(2, "get_tactics_blueprint_status", {
      playStyle: "HighPress",
    });
  });

  /**
   * Given a slot of the formation and a position of its line
   * When the slot is moved
   * Then the one set_slot_position command is asked, with the slot's index and the position's name.
   */
  it("moves a slot through the set_slot_position command", async () => {
    mockedInvoke.mockResolvedValue({});

    await setSlotPosition(6, "DefensiveMidfielder");

    expect(mockedInvoke).toHaveBeenCalledWith("set_slot_position", {
      careerToken: 0,
      slotIndex: 6,
      position: "DefensiveMidfielder",
    });
  });

  /**
   * Given a slot of the formation and a spot on the pitch
   * When the slot is stood there, and then put back where the formation draws it
   * Then the one set_slot_spot command is asked each time, with the slot's index and the spot, and
   *      with no spot for the put-back: the career token rides along, since it writes the game.
   */
  it("stands a slot at a spot, and puts it back, through the set_slot_spot command", async () => {
    mockedInvoke.mockResolvedValue({});

    await setSlotSpot(6, { depth: 68, lateral: 37 });
    await setSlotSpot(6, null);

    expect(mockedInvoke).toHaveBeenNthCalledWith(1, "set_slot_spot", {
      careerToken: 0,
      slotIndex: 6,
      spot: { depth: 68, lateral: 37 },
    });
    expect(mockedInvoke).toHaveBeenNthCalledWith(2, "set_slot_spot", {
      careerToken: 0,
      slotIndex: 6,
      spot: null,
    });
  });

  /**
   * Given a backend that refuses the spot (it is off the pitch)
   * When the slot is stood there
   * Then the caller is given the backend's key to show, not a swallowed failure.
   */
  it("hands a refused spot's key to the caller", async () => {
    mockedInvoke.mockRejectedValue("be.error.slotSpotOffThePitch");

    await expect(setSlotSpot(9, { depth: 140, lateral: 50 })).rejects.toBe(
      "be.error.slotSpotOffThePitch",
    );
  });

  /**
   * Given a preset
   * When it is applied whole, and, in another call, keeping the manager's instructions
   * Then the whole preset sends no `keepInstructions`, and keeping sends `keepInstructions: true`,
   *      both through the one apply_tactic_preset command.
   */
  it("applies a preset whole, or keeping the manager's instructions, in one command", async () => {
    mockedInvoke.mockResolvedValue({});

    await applyTacticPreset("3-4-3", "HighPress");
    await applyTacticPreset("3-4-3", "HighPress", true);

    expect(mockedInvoke).toHaveBeenNthCalledWith(1, "apply_tactic_preset", {
      careerToken: 0,
      formation: "3-4-3",
      playStyle: "HighPress",
    });
    expect(mockedInvoke).toHaveBeenNthCalledWith(2, "apply_tactic_preset", {
      careerToken: 0,
      formation: "3-4-3",
      keepInstructions: true,
      playStyle: "HighPress",
    });
  });

  it("calls the set player squad role backend command", async () => {
    const response = { manager: { id: "manager-1" } };
    mockedInvoke.mockResolvedValueOnce(response);

    await expect(setPlayerSquadRole("player-1", "Youth")).resolves.toBe(response);
    expect(mockedInvoke).toHaveBeenCalledWith("set_player_squad_role", {
      careerToken: 0,
      playerId: "player-1",
      squadRole: "Youth",
    });
  });
  // Given the backend squad projection, when the service fetches it, then the
  // eligibility verdict reaches the UI without a client-side eligibility rule.
  it("passes backend match-day eligibility through the roster service", async () => {
    const response = [{ id: "youth", squad_role: "Youth", match_day_eligible: true }];
    mockedInvoke.mockResolvedValueOnce(response);
    await expect(getSquad("club")).resolves.toBe(response);
    expect(mockedInvoke).toHaveBeenCalledWith("get_squad", { teamId: "club" });
  });

  // Given a missing backend session, when the squad is fetched, then the service
  // rejects with the backend error so its caller can handle it.
  it("propagates a roster request failure", async () => {
    mockedInvoke.mockRejectedValueOnce("be.error.noActiveGameSession");
    await expect(getSquad("club")).rejects.toBe("be.error.noActiveGameSession");
  });
});
