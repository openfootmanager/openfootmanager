import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { fetchFinalTable } from "./competitionsService";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
const mockedInvoke = vi.mocked(invoke);

beforeEach(() => {
  mockedInvoke.mockReset();
});

describe("fetchFinalTable", () => {
  /**
   * Given a league that shows its own table
   * When its final table is asked for
   * Then the command is called with the league's id and null comes back
   */
  it("asks the backend for one league's final table", async () => {
    mockedInvoke.mockResolvedValueOnce(null);

    await expect(fetchFinalTable("abroad")).resolves.toBeNull();
    expect(mockedInvoke).toHaveBeenCalledWith("get_final_table", { competitionId: "abroad" });
  });

  /**
   * Given a league the career does not have
   * When its final table is asked for
   * Then the backend's error reaches the caller
   */
  it("passes on the backend's error", async () => {
    mockedInvoke.mockRejectedValueOnce("be.error.competitionNotFound");

    await expect(fetchFinalTable("nowhere")).rejects.toBe("be.error.competitionNotFound");
  });
});
