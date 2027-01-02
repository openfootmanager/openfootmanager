import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";

import { channelSwitchPlan, switchChannel } from "./channelSwitchService";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

const mockedInvoke = vi.mocked(invoke);

const PLAN = {
  target: "nightly",
  route: "installer",
  download_page: "https://github.com/openfootmanager/openfootmanager/releases",
};

describe("channelSwitchService", () => {
  beforeEach(() => {
    mockedInvoke.mockReset();
  });

  /**
   * Given Settings opening
   * When it asks where a channel switch goes
   * Then the plan command is invoked with no arguments, and its plan comes back unchanged.
   */
  it("reads the switch plan from the backend", async () => {
    mockedInvoke.mockResolvedValue(PLAN);

    await expect(channelSwitchPlan()).resolves.toEqual(PLAN);
    expect(mockedInvoke).toHaveBeenCalledWith("channel_switch_plan");
  });

  /**
   * Given the player confirming a switch
   * When the service runs it
   * Then the switch command is invoked with no arguments, and its outcome comes back unchanged.
   */
  it("runs the switch in the backend", async () => {
    mockedInvoke.mockResolvedValue("installer_started");

    await expect(switchChannel()).resolves.toBe("installer_started");
    expect(mockedInvoke).toHaveBeenCalledWith("switch_channel");
  });
});
