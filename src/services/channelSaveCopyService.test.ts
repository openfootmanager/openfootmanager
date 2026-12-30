import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";

import {
  answerChannelSaveCopyOffer,
  copyOtherChannelSaves,
  channelSaveCopyOffer,
  channelSaveCopyPlan,
} from "./channelSaveCopyService";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

const mockedInvoke = vi.mocked(invoke);

describe("channelSaveCopyService", () => {
  beforeEach(() => {
    mockedInvoke.mockReset();
  });

  /**
   * Given the main menu opening,
   * when it asks for the copy offer,
   * then the offer command is invoked with no arguments.
   */
  it("asks the backend whether there is an offer to copy the stable saves", async () => {
    mockedInvoke.mockResolvedValueOnce(null);

    await expect(channelSaveCopyOffer()).resolves.toBeNull();

    expect(mockedInvoke).toHaveBeenCalledWith("channel_save_copy_offer");
  });

  /**
   * Given the player's answer,
   * when it is sent,
   * then the answer command gets it as `copy` and its report comes back unchanged.
   */
  it("sends the player's answer and returns the backend's report", async () => {
    const report = { copied: [], copied_as_new: [], already_present: [], newer: [], failed: [] };
    mockedInvoke.mockResolvedValueOnce(report);

    await expect(answerChannelSaveCopyOffer(true)).resolves.toBe(report);

    expect(mockedInvoke).toHaveBeenCalledWith("answer_channel_save_copy_offer", { copy: true });
  });

  /**
   * Given a backend that rejects the answer with an error key,
   * when it is sent,
   * then the key reaches the caller, which turns it into words.
   */
  it("passes on the backend's error key when the answer fails", async () => {
    mockedInvoke.mockRejectedValueOnce("be.error.saveManagerUnavailable");

    await expect(answerChannelSaveCopyOffer(false)).rejects.toBe("be.error.saveManagerUnavailable");
  });

  /**
   * Given Settings opening,
   * when it asks what it can copy from the stable build,
   * then the plan command is invoked with no arguments.
   */
  it("asks the backend what Settings can copy", async () => {
    mockedInvoke.mockResolvedValueOnce(null);

    await expect(channelSaveCopyPlan()).resolves.toBeNull();

    expect(mockedInvoke).toHaveBeenCalledWith("channel_save_copy_plan");
  });

  /**
   * Given the player copying from Settings,
   * when the copy is sent,
   * then the Settings copy command runs and its report comes back unchanged.
   */
  it("copies from Settings and returns the backend's report", async () => {
    const report = { copied: [], copied_as_new: [], already_present: [], newer: [], failed: [] };
    mockedInvoke.mockResolvedValueOnce(report);

    await expect(copyOtherChannelSaves()).resolves.toBe(report);

    expect(mockedInvoke).toHaveBeenCalledWith("copy_other_channel_saves");
  });
});
