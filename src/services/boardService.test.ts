import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { getBoardExpectation } from "./boardService";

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
});
