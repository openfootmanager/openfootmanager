import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";

import { careersPlayedOnThere, deleteCareerPlayedOnThere } from "./channelSaveDeleteService";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

const mockedInvoke = vi.mocked(invoke);

describe("channelSaveDeleteService", () => {
  beforeEach(() => {
    mockedInvoke.mockReset();
  });

  /**
   * Given Settings opening,
   * when it asks which careers here the other build has played on since,
   * then the list command is invoked with no arguments and its answer passed on.
   */
  it("asks the backend for the careers further along in the other build", async () => {
    const list = { there: "nightly", careers: [] };
    mockedInvoke.mockResolvedValueOnce(list);

    await expect(careersPlayedOnThere()).resolves.toEqual(list);
    expect(mockedInvoke).toHaveBeenCalledWith("careers_played_on_there");
  });

  /**
   * Given the player confirming the delete of one career,
   * when the delete is sent,
   * then the delete command is invoked with that career's id and its outcome passed on.
   */
  it("deletes one career here by its id", async () => {
    mockedInvoke.mockResolvedValueOnce("deleted");

    await expect(deleteCareerPlayedOnThere("save-treble")).resolves.toBe("deleted");
    expect(mockedInvoke).toHaveBeenCalledWith("delete_career_played_on_there", {
      saveId: "save-treble",
    });
  });

  /**
   * Given the backend refusing the list (its saves folder unreadable),
   * when Settings asks for it,
   * then the refusal reaches the caller unchanged, for it to report.
   */
  it("passes on a refused list", async () => {
    mockedInvoke.mockRejectedValueOnce("be.error.saveIndex.loadFailed");

    await expect(careersPlayedOnThere()).rejects.toBe("be.error.saveIndex.loadFailed");
  });

  /**
   * Given the backend refusing a delete (another window copying careers),
   * when the delete is sent,
   * then the refusal reaches the caller unchanged, for it to report.
   */
  it("passes on a refused delete", async () => {
    mockedInvoke.mockRejectedValueOnce("be.error.saveCopy.busy");

    await expect(deleteCareerPlayedOnThere("save-treble")).rejects.toBe("be.error.saveCopy.busy");
  });
});
