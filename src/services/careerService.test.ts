import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { MissedDaysProgress } from "../store/generated/MissedDaysProgress";
import type { FakeChannel } from "../test-utils/tauriChannel";
import { type ClubChoice, loadGame, selectTeam, startNewGame } from "./careerService";

vi.mock("@tauri-apps/api/core", async () => {
  const { FakeChannel } = await import("../test-utils/tauriChannel");
  return { invoke: vi.fn(), Channel: FakeChannel };
});

const CHOICE: ClubChoice = {
  teamId: "team-1",
  followedRegionIds: ["europe"],
  followedCompetitionIds: ["epl"],
};

/** A backend that reports one missed day while the command runs, then settles as told. */
function backendThatPlaysADay(settle: () => unknown) {
  vi.mocked(invoke).mockImplementation(async (_command, args) => {
    sentChannel(args).onmessage({ days_played: 1, days: 3 });
    return settle();
  });
}

function sentChannel(args: unknown): FakeChannel<MissedDaysProgress> {
  return (args as { onProgress: FakeChannel<MissedDaysProgress> }).onProgress;
}

describe("selectTeam", () => {
  beforeEach(() => {
    vi.mocked(invoke).mockReset();
  });

  /**
   * Given a backend that plays a missed day and then answers with the game
   * When a career begins at a club
   * Then the club and what is followed are sent, the day reaches the caller, and the game comes back
   */
  it("reports each missed day and returns the game", async () => {
    const game = { manager: { display_name: "Sam Boss" } };
    backendThatPlaysADay(() => game);
    const onMissedDay = vi.fn();

    await expect(selectTeam(CHOICE, onMissedDay)).resolves.toBe(game);

    // Written out: the command takes an argument it does not know as one that was left out.
    expect(invoke).toHaveBeenCalledWith("select_team", {
      teamId: "team-1",
      followedRegionIds: ["europe"],
      followedCompetitionIds: ["epl"],
      onProgress: expect.anything(),
    });
    expect(onMissedDay.mock.calls).toEqual([[{ days_played: 1, days: 3 }]]);
  });

  /**
   * Given a career that begins, and one the backend refuses
   * When a message arrives on its channel afterwards
   * Then nobody hears it
   */
  it.each([
    ["begins", () => ({}), "fulfilled"],
    ["is refused", () => Promise.reject("be.error.saveNotFound"), "rejected"],
  ])("stops listening once the career %s", async (_outcome, settle, status) => {
    backendThatPlaysADay(settle);
    const onMissedDay = vi.fn();
    const [start] = await Promise.allSettled([selectTeam(CHOICE, onMissedDay)]);
    expect(start.status).toBe(status);
    onMissedDay.mockClear();

    sentChannel(vi.mocked(invoke).mock.calls[0][1]).onmessage({ days_played: 2, days: 3 });

    expect(onMissedDay).not.toHaveBeenCalled();
  });

  /**
   * Given a backend that refuses the career
   * When it is asked for
   * Then the caller gets the backend's key, to show in the player's language
   */
  it("passes on a refusal", async () => {
    backendThatPlaysADay(() => Promise.reject("be.error.saveNotFound"));

    await expect(selectTeam(CHOICE, vi.fn())).rejects.toBe("be.error.saveNotFound");
  });
});

describe("startNewGame", () => {
  beforeEach(() => {
    vi.mocked(invoke).mockReset();
  });

  /**
   * Given a backend that plays a day of the past and then answers with the game
   * When a new game is started
   * Then the manager and the world are sent, the day reaches the caller, the game comes back, and a
   *      later message on the channel reaches nobody
   */
  it("reports each day of the past until the world is built", async () => {
    const choice = {
      firstName: "Ada",
      lastName: "Lovelace",
      dob: "1980-01-01",
      nationality: "GB",
      startupOptions: { startYear: 2032, startPhase: "seasonStart", historyDepthYears: 12 },
      packageIds: ["premier-league"],
    };
    const game = { manager: { display_name: "Ada Lovelace" } };
    backendThatPlaysADay(() => game);
    const onPastDay = vi.fn();

    await expect(startNewGame(choice, onPastDay)).resolves.toBe(game);

    expect(invoke).toHaveBeenCalledWith("start_new_game", {
      ...choice,
      onProgress: expect.anything(),
    });
    sentChannel(vi.mocked(invoke).mock.calls[0][1]).onmessage({ days_played: 2, days: 3 });
    expect(onPastDay.mock.calls).toEqual([[{ days_played: 1, days: 3 }]]);
  });
});

describe("loadGame", () => {
  beforeEach(() => {
    vi.mocked(invoke).mockReset();
  });

  /**
   * Given a backend that plays a day a save missed and then answers with its manager's name
   * When the save is loaded
   * Then the save is named, the day reaches the caller, the name comes back, and a later message on
   *      the channel reaches nobody
   */
  it("reports each missed day until the save is loaded", async () => {
    backendThatPlaysADay(() => "Sam Boss");
    const onMissedDay = vi.fn();

    await expect(loadGame("save-1", onMissedDay)).resolves.toBe("Sam Boss");

    expect(invoke).toHaveBeenCalledWith("load_game", {
      saveId: "save-1",
      onProgress: expect.anything(),
    });
    sentChannel(vi.mocked(invoke).mock.calls[0][1]).onmessage({ days_played: 2, days: 3 });
    expect(onMissedDay.mock.calls).toEqual([[{ days_played: 1, days: 3 }]]);
  });
});
