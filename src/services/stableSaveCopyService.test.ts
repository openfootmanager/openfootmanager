import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";

import { answerStableSaveCopyOffer, stableSaveCopyOffer } from "./stableSaveCopyService";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

const mockedInvoke = vi.mocked(invoke);

describe("stableSaveCopyService", () => {
  beforeEach(() => {
    mockedInvoke.mockReset();
  });

  it("asks the backend whether there is an offer to copy the stable saves", async () => {
    mockedInvoke.mockResolvedValueOnce(null);

    await expect(stableSaveCopyOffer()).resolves.toBeNull();

    expect(mockedInvoke).toHaveBeenCalledWith("stable_save_copy_offer");
  });

  it("sends the player's answer and returns the backend's report", async () => {
    const report = { copied: [], already_present: [], newer: [], failed: [] };
    mockedInvoke.mockResolvedValueOnce(report);

    await expect(answerStableSaveCopyOffer(true)).resolves.toBe(report);

    expect(mockedInvoke).toHaveBeenCalledWith("answer_stable_save_copy_offer", { copy: true });
  });

  it("passes on the backend's error key when the answer fails", async () => {
    mockedInvoke.mockRejectedValueOnce("be.error.saveManagerUnavailable");

    await expect(answerStableSaveCopyOffer(false)).rejects.toBe(
      "be.error.saveManagerUnavailable",
    );
  });
});
