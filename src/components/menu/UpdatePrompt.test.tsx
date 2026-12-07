import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const checkForUpdate = vi.fn();
const installUpdate = vi.fn();
const openUrl = vi.fn();
const logError = vi.fn();

vi.mock("../../services/updateService", () => ({
  checkForUpdate: () => checkForUpdate(),
  installUpdate: (version: string) => installUpdate(version),
}));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: (url: string) => openUrl(url) }));
vi.mock("../../lib/logger", () => ({ logError: (message: string) => logError(message) }));
vi.mock("../../utils/backendI18n", () => ({
  resolveBackendError: (error: unknown) => `resolved:${String(error)}`,
}));
vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) =>
      options ? `${key} ${JSON.stringify(options)}` : key,
    i18n: { language: "en" },
  }),
}));

import { UpdatePrompt } from "./UpdatePrompt";

const IN_APP = {
  version: "0.4.1",
  current_version: "0.4.0",
  notes: "Faster matches.\nNew kits.",
  published_at: "2027-01-10T03:40:00Z",
  route: "in_app",
  download_page: "https://github.com/openfootmanager/openfootmanager/releases/latest",
  install_without_asking: false,
};
const PACKAGE = { ...IN_APP, route: "download_page" };

describe("UpdatePrompt", () => {
  beforeEach(() => {
    checkForUpdate.mockReset().mockResolvedValue(null);
    // The install never settles on success: the game restarts.
    installUpdate.mockReset().mockReturnValue(new Promise(() => undefined));
    openUrl.mockReset().mockResolvedValue(undefined);
    logError.mockReset();
  });

  /**
   * Given nothing to offer,
   * when the main menu opens,
   * then no dialog appears.
   */
  it("shows nothing when there is no update", async () => {
    render(<UpdatePrompt />);

    await waitFor(() => expect(checkForUpdate).toHaveBeenCalled());
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  /**
   * Given the check failed (the feed is unreachable),
   * when the main menu opens,
   * then no dialog appears and the failure is only logged: a courtesy never blocks the menu.
   */
  it("logs a failed check and shows nothing", async () => {
    checkForUpdate.mockRejectedValue("be.error.update.checkFailed");
    render(<UpdatePrompt />);

    await waitFor(() => expect(logError).toHaveBeenCalled());
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  /**
   * Given an update this build installs itself, with auto-install off,
   * when the main menu opens,
   * then the player sees the new version and what it brings, and nothing installs until they
   * choose to.
   */
  it("shows the version and its notes, and waits for the player", async () => {
    checkForUpdate.mockResolvedValue(IN_APP);
    render(<UpdatePrompt />);

    const dialog = await screen.findByRole("dialog", { name: "updatePrompt.title" });
    expect(dialog).toHaveTextContent('"version":"0.4.1"');
    expect(dialog).toHaveTextContent('"current":"0.4.0"');
    expect(dialog).toHaveTextContent("Faster matches.");
    expect(dialog).toHaveTextContent("New kits.");
    expect(installUpdate).not.toHaveBeenCalled();
  });

  /**
   * Given release notes holding markup,
   * when they are shown,
   * then they read as plain text: the feed is not signed, so nothing in it is interpreted.
   */
  it("shows the notes as plain text", async () => {
    checkForUpdate.mockResolvedValue({ ...IN_APP, notes: "<b>bold</b> <img src=x>" });
    render(<UpdatePrompt />);

    const dialog = await screen.findByRole("dialog", { name: "updatePrompt.title" });
    expect(dialog).toHaveTextContent("<b>bold</b> <img src=x>");
    expect(dialog.querySelector("b")).toBeNull();
    expect(dialog.querySelector("img")).toBeNull();
  });

  /**
   * Given the update shown,
   * when the player chooses to install,
   * then exactly that version installs, and the dialog says the game will restart.
   */
  it("installs the version shown when the player confirms", async () => {
    checkForUpdate.mockResolvedValue(IN_APP);
    render(<UpdatePrompt />);

    fireEvent.click(await screen.findByRole("button", { name: "updatePrompt.install" }));

    expect(installUpdate).toHaveBeenCalledWith("0.4.1");
    expect(await screen.findByRole("status")).toHaveTextContent("updatePrompt.installing");
    expect(screen.queryByRole("button", { name: "updatePrompt.later" })).toBeNull();
  });

  /**
   * Given the update shown,
   * when the player chooses "Later",
   * then the dialog closes and nothing installs.
   */
  it("closes without installing when the player chooses later", async () => {
    checkForUpdate.mockResolvedValue(IN_APP);
    render(<UpdatePrompt />);

    fireEvent.click(await screen.findByRole("button", { name: "updatePrompt.later" }));

    expect(screen.queryByRole("dialog")).toBeNull();
    expect(installUpdate).not.toHaveBeenCalled();
  });

  /**
   * Given auto-install on,
   * when the main menu finds an update,
   * then it installs at once, without asking, and the player is told the game will restart.
   */
  it("installs at once when auto-install is on", async () => {
    checkForUpdate.mockResolvedValue({ ...IN_APP, install_without_asking: true });
    render(<UpdatePrompt />);

    expect(await screen.findByRole("status")).toHaveTextContent("updatePrompt.installing");
    expect(installUpdate).toHaveBeenCalledWith("0.4.1");
    expect(screen.queryByRole("button", { name: "updatePrompt.install" })).toBeNull();
  });

  /**
   * Given an install that fails (a bad download or signature),
   * when it is reported,
   * then the player reads why, and can close the dialog and keep playing.
   */
  it("explains a failed install and lets the player close it", async () => {
    checkForUpdate.mockResolvedValue(IN_APP);
    installUpdate.mockRejectedValue("be.error.update.installFailed");
    render(<UpdatePrompt />);

    fireEvent.click(await screen.findByRole("button", { name: "updatePrompt.install" }));

    expect(await screen.findByText("resolved:be.error.update.installFailed")).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: "common.close" }));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  /**
   * Given a deb or rpm install,
   * when an update is found,
   * then the player is told to download it, the download page opens on request, and there is no
   * way to install it from the game.
   */
  it("sends a package install to the download page", async () => {
    checkForUpdate.mockResolvedValue(PACKAGE);
    render(<UpdatePrompt />);

    const dialog = await screen.findByRole("dialog", { name: "updatePrompt.title" });
    expect(dialog).toHaveTextContent("updatePrompt.packageInstall");
    expect(screen.queryByRole("button", { name: "updatePrompt.install" })).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "updatePrompt.openDownloadPage" }));

    expect(openUrl).toHaveBeenCalledWith(PACKAGE.download_page);
    expect(installUpdate).not.toHaveBeenCalled();
  });
});
