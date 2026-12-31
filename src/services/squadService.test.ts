import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";

import {
  applyTacticPreset,
  getSquad,
  getMoraleBands,
  getTacticsBlueprintStatus,
  setPlayerSquadRole,
  setSlotPosition,
} from "./squadService";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

const mockedInvoke = vi.mocked(invoke);

describe("squadService", () => {
  beforeEach(() => {
    mockedInvoke.mockReset();
  });

  /** Given a table, when the service reads it, then the indexed entries pass through unchanged. */
  it("requests the morale table without a career", async () => {
    const entries = [
      { label_key: "tactics.moraleLevels.poor", tone: "low", low: true, high: false },
    ];
    mockedInvoke.mockResolvedValue(entries);
    expect(await getMoraleBands()).toBe(entries);
    expect(mockedInvoke).toHaveBeenCalledWith("get_morale_bands");
  });

  /** Given a failed request, when the service reads morale levels, then the loader sees the failure. */
  it("propagates a failed morale request", async () => {
    mockedInvoke.mockRejectedValue(new Error("offline"));
    await expect(getMoraleBands()).rejects.toThrow("offline");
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
