import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";

import { checkForUpdate, dismissUpdate, installUpdate } from "./updateService";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

const mockedInvoke = vi.mocked(invoke);

const OFFER = {
  version: "0.4.1",
  current_version: "0.4.0",
  notes: "Faster matches.",
  route: "in_app",
  download_page: "https://github.com/openfootmanager/openfootmanager/releases/latest",
  install_without_asking: false,
};

describe("updateService", () => {
  beforeEach(() => {
    mockedInvoke.mockReset();
  });

  /**
   * Given the main menu opening,
   * when it asks whether there is an update,
   * then the check command is invoked with no arguments, and its offer comes back unchanged.
   */
  it("asks the backend for this build's update", async () => {
    mockedInvoke.mockResolvedValueOnce(OFFER);

    await expect(checkForUpdate()).resolves.toEqual(OFFER);

    expect(mockedInvoke).toHaveBeenCalledWith("check_for_update");
  });

  /**
   * Given nothing to offer (not allowed, already asked this launch, or nothing newer),
   * when the main menu asks,
   * then it gets null.
   */
  it("returns null when there is no update to offer", async () => {
    mockedInvoke.mockResolvedValueOnce(null);

    await expect(checkForUpdate()).resolves.toBeNull();
  });

  /**
   * Given the player confirmed an update,
   * when it is installed,
   * then the install command gets exactly the version they were shown.
   */
  it("installs exactly the version the player confirmed", async () => {
    mockedInvoke.mockResolvedValueOnce(undefined);

    await installUpdate("0.4.1");

    expect(mockedInvoke).toHaveBeenCalledWith("install_update", { version: "0.4.1" });
  });

  /**
   * Given the player answered the offer without installing,
   * when the answer is recorded,
   * then the dismiss command is invoked with no arguments.
   */
  it("records that the player answered the offer", async () => {
    mockedInvoke.mockResolvedValueOnce(undefined);

    await dismissUpdate();

    expect(mockedInvoke).toHaveBeenCalledWith("dismiss_update");
  });
});
