import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { type GameStateData, useGameStore } from "../store/gameStore";
import {
  autoSelectMatchEleven,
  getLiveMatchUserSide,
  getLivePlayerStatus,
  getMatchSnapshot,
  getRolesAfterSubstitutions,
  stepLiveMatch,
} from "./liveMatchService";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const mockedInvoke = vi.mocked(invoke);

describe("liveMatchService", () => {
  beforeEach(() => {
    mockedInvoke.mockReset();
    useGameStore.setState({ gameState: null });
  });

  /**
   * Given a live match in the career installed with token 42
   * When the screen steps it by one
   * Then the backend's step command is asked for exactly one minute, with that career's token,
   * and its results come back.
   */
  it("steps the live match by the minutes asked for, for the career on screen", async () => {
    useGameStore.setState({ gameState: { career_token: 42 } as unknown as GameStateData });
    const results = [{ minute: 121, phase: "PenaltyShootout", events: [] }];
    mockedInvoke.mockResolvedValueOnce(results);

    await expect(stepLiveMatch(1)).resolves.toBe(results);
    expect(mockedInvoke).toHaveBeenCalledWith("step_live_match", { minutes: 1, careerToken: 42 });
  });

  /**
   * Given a match waiting at kick-off in the career installed with token 42
   * When the screen asks for the best eleven
   * Then the backend picks it, for that career, and its snapshot comes back.
   */
  it("has the backend field the best eleven, for the career on screen", async () => {
    useGameStore.setState({ gameState: { career_token: 42 } as unknown as GameStateData });
    const snapshot = { phase: "PreKickOff" };
    mockedInvoke.mockResolvedValueOnce(snapshot);

    await expect(autoSelectMatchEleven()).resolves.toBe(snapshot);
    expect(mockedInvoke).toHaveBeenCalledWith("auto_select_match_eleven", { careerToken: 42 });
  });

  /**
   * Given a live match
   * When the screen asks where it stands
   * Then the backend's snapshot command answers.
   */
  it("reads the live match's snapshot", async () => {
    const snapshot = { phase: "PenaltyShootout" };
    mockedInvoke.mockResolvedValueOnce(snapshot);

    await expect(getMatchSnapshot()).resolves.toBe(snapshot);
    expect(mockedInvoke).toHaveBeenCalledWith("get_match_snapshot");
  });

  /**
   * Given a live match the user plays in
   * When the screen asks how his players stand
   * Then the backend's live-status command answers.
   */
  it("reads how the user's players stand in the live match", async () => {
    const status = { players: {} };
    mockedInvoke.mockResolvedValueOnce(status);

    await expect(getLivePlayerStatus()).resolves.toBe(status);
    expect(mockedInvoke).toHaveBeenCalledWith("get_live_player_status");
  });

  /**
   * Given a live match the user manages the away side of
   * When the screen asks which side the user manages
   * Then the backend's command answers that side.
   */
  it("reads the side the user manages in the live match", async () => {
    mockedInvoke.mockResolvedValueOnce("Away");

    await expect(getLiveMatchUserSide()).resolves.toBe("Away");
    expect(mockedInvoke).toHaveBeenCalledWith("get_live_match_user_side");
  });

  /**
   * Given a live match the user only watches
   * When the screen asks which side the user manages
   * Then the answer is none.
   */
  it("reads no side for a live match the user only watches", async () => {
    mockedInvoke.mockResolvedValueOnce(null);

    await expect(getLiveMatchUserSide()).resolves.toBeNull();
  });

  /**
   * Given no live match in progress
   * When the screen asks which side the user manages
   * Then the backend's refusal reaches the caller as it was given.
   */
  it("passes on the refusal when there is no live match", async () => {
    mockedInvoke.mockRejectedValueOnce("be.error.noActiveLiveMatch");

    await expect(getLiveMatchUserSide()).rejects.toBe("be.error.noActiveLiveMatch");
  });

  /**
   * Given two swaps lined up on the user's bench
   * When the screen asks what role each substitute would have on coming on
   * Then the backend's roles command answers for both in order, asked with the swaps in its own field names, and
   *      a swap it would refuse comes back as null.
   */
  it("asks the backend what role each lined-up substitute would have, in order", async () => {
    mockedInvoke.mockResolvedValueOnce(["Standard", null]);
    const swaps = [
      { offId: "off1", onId: "on1" },
      { offId: "off2", onId: "on2" },
    ];

    await expect(getRolesAfterSubstitutions(swaps)).resolves.toEqual(["Standard", null]);
    // The wire shape the backend's `StagedSwap` reads (see `the_swaps_arrive_as_the_screen_sends_them`
    // in src-tauri/src/commands/live_match.rs, which deserializes this same payload).
    expect(mockedInvoke).toHaveBeenCalledWith("get_roles_after_substitutions", {
      swaps: [
        { playerOffId: "off1", playerOnId: "on1" },
        { playerOffId: "off2", playerOnId: "on2" },
      ],
    });
  });
});
