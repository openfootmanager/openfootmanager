import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";

import {
  getBoardExpectation,
  getCareerStartBoardPreview,
  getJobBoardPreview,
} from "./boardService";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
const mockedInvoke = vi.mocked(invoke);

beforeEach(() => {
  mockedInvoke.mockReset();
});

describe("boardService", () => {
  /**
   * Given a user the board has set no mandate
   * When the board's expectation is asked for
   * Then the command is called and its null comes back as it is, not as an error
   */
  it("asks the backend for the board's expectation and passes on its null", async () => {
    mockedInvoke.mockResolvedValueOnce(null);

    await expect(getBoardExpectation()).resolves.toBeNull();
    expect(mockedInvoke).toHaveBeenCalledWith("get_board_expectation");
  });

  /**
   * Given no active game
   * When the board's expectation is asked for
   * Then the backend's translated error reaches the caller
   */
  it("passes on the backend's error", async () => {
    mockedInvoke.mockRejectedValueOnce("be.error.noActiveGameSession");

    await expect(getBoardExpectation()).rejects.toBe("be.error.noActiveGameSession");
  });

  /**
   * Given a club whose board would set no target
   * When its preview is asked for, for a job there and for a career that begins there
   * Then each has its own command, called for that club, and its null comes back as it is
   */
  it.each([
    [getJobBoardPreview, "get_job_board_preview"],
    [getCareerStartBoardPreview, "get_career_start_board_preview"],
  ])("asks what a club's board would ask of the user (%#)", async (ask, command) => {
    mockedInvoke.mockResolvedValueOnce(null);

    await expect(ask("team-2")).resolves.toBeNull();
    expect(mockedInvoke).toHaveBeenCalledWith(command, { teamId: "team-2" });
  });
});
