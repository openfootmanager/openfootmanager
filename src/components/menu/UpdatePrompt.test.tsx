import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const checkForUpdate = vi.fn();
const installUpdate = vi.fn();
const dismissUpdate = vi.fn();
const openUrl = vi.fn();
const logError = vi.fn();

vi.mock("../../services/updateService", () => ({
  checkForUpdate: () => checkForUpdate(),
  installUpdate: (version: string) => installUpdate(version),
  dismissUpdate: () => dismissUpdate(),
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
    dismissUpdate.mockReset().mockResolvedValue(undefined);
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
    expect(dismissUpdate).toHaveBeenCalledTimes(1);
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
    // The install starts in an effect, which runs after the dialog is on screen: wait for it,
    // not for the dialog.
    await waitFor(() => expect(installUpdate).toHaveBeenCalledWith("0.4.1"));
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
    expect(dismissUpdate).toHaveBeenCalledTimes(1);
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

  /**
   * Given a package install whose browser could not be opened,
   * when the player asks for the download page,
   * then they are told so, with the address to open themselves, and the failure is logged.
   */
  it("gives the address when the download page cannot be opened", async () => {
    checkForUpdate.mockResolvedValue(PACKAGE);
    openUrl.mockRejectedValue(new Error("no browser"));
    render(<UpdatePrompt />);

    fireEvent.click(await screen.findByRole("button", { name: "updatePrompt.openDownloadPage" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(PACKAGE.download_page);
    expect(logError).toHaveBeenCalled();
  });

  /**
   * Given an install under way,
   * when the player presses Escape,
   * then the dialog stays: the download carries on, and its failure must still be seen.
   */
  it("cannot be dismissed with Escape while installing", async () => {
    checkForUpdate.mockResolvedValue(IN_APP);
    render(<UpdatePrompt />);
    fireEvent.click(await screen.findByRole("button", { name: "updatePrompt.install" }));
    await screen.findByRole("status");

    fireEvent.keyDown(window, { key: "Escape" });

    expect(screen.getByRole("dialog")).toBeVisible();
    expect(screen.getByRole("status")).toHaveTextContent("updatePrompt.installing");
  });

  /**
   * Given the update offered,
   * when the player presses Escape,
   * then the dialog closes without installing, like "Later".
   */
  it("closes the offer with Escape without installing", async () => {
    checkForUpdate.mockResolvedValue(IN_APP);
    render(<UpdatePrompt />);
    const dialog = await screen.findByRole("dialog", { name: "updatePrompt.title" });
    // The dialog marks itself as the top one and moves focus in effects after it appears; a key
    // event before they run is not the dialog's yet. Focus is the signal they have run.
    await waitFor(() => expect(dialog.contains(document.activeElement)).toBe(true));

    fireEvent.keyDown(window, { key: "Escape" });

    expect(screen.queryByRole("dialog")).toBeNull();
    expect(installUpdate).not.toHaveBeenCalled();
    expect(dismissUpdate).toHaveBeenCalledTimes(1);
  });

  /**
   * Given each step of the dialog (offer, installing, failed),
   * when it appears,
   * then focus is on its heading, so a screen reader reads the new step.
   */
  it("moves focus to the heading of each step", async () => {
    checkForUpdate.mockResolvedValue(IN_APP);
    let failInstall: (reason: unknown) => void = () => undefined;
    installUpdate.mockReturnValue(
      new Promise((_, reject) => {
        failInstall = reject;
      }),
    );
    render(<UpdatePrompt />);

    await waitFor(() =>
      expect(screen.getByRole("heading", { name: "updatePrompt.title" })).toHaveFocus(),
    );
    fireEvent.click(screen.getByRole("button", { name: "updatePrompt.install" }));
    await waitFor(() =>
      expect(screen.getByRole("heading", { name: "updatePrompt.installingTitle" })).toHaveFocus(),
    );
    const installingHeading = screen.getByRole("heading", { name: "updatePrompt.installingTitle" });
    failInstall("be.error.update.installFailed");
    await waitFor(() =>
      expect(screen.getByRole("heading", { name: "updatePrompt.failedTitle" })).toHaveFocus(),
    );
    // A new heading, not the old one retitled: focusing the element that already has focus
    // announces nothing, and the installing step leaves nothing else to hold focus.
    expect(screen.getByRole("heading", { name: "updatePrompt.failedTitle" })).not.toBe(
      installingHeading,
    );
  });

  /**
   * Given an install that fails while the player waits on the installing step,
   * when the failure comes back,
   * then it is announced at once, not left for the player to find.
   */
  it("announces a failed install", async () => {
    checkForUpdate.mockResolvedValue({ ...IN_APP, install_without_asking: true });
    installUpdate.mockRejectedValue("be.error.update.installFailed");
    render(<UpdatePrompt />);

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "resolved:be.error.update.installFailed",
    );
  });

  /**
   * Given auto-install on, in a development build's strict mode (effects run twice),
   * when the main menu finds an update,
   * then it is installed once.
   */
  it("starts one install even when effects run twice", async () => {
    checkForUpdate.mockResolvedValue({ ...IN_APP, install_without_asking: true });
    render(<UpdatePrompt />, { reactStrictMode: true });

    // The install starts in an effect, which runs after the dialog is on screen: waiting for the
    // dialog alone can look before it has run. Wait for the first install, then let any
    // second run of the effect happen before counting.
    await waitFor(() => expect(installUpdate).toHaveBeenCalled());
    await act(async () => {});
    expect(installUpdate).toHaveBeenCalledTimes(1);
  });

  /**
   * Given an update published without release notes,
   * when it is offered,
   * then the player is told there are none, rather than shown an empty box.
   */
  it("says so when an update has no release notes", async () => {
    checkForUpdate.mockResolvedValue({ ...IN_APP, notes: "  " });
    render(<UpdatePrompt />);

    const dialog = await screen.findByRole("dialog", { name: "updatePrompt.title" });
    expect(dialog).toHaveTextContent("updatePrompt.noNotes");
  });

  /**
   * Given an offer on screen,
   * when the main menu goes away without the player answering (they clicked Continue),
   * then nothing is recorded: the next main menu offers it again.
   */
  it("does not answer for the player when the menu goes away", async () => {
    checkForUpdate.mockResolvedValue(IN_APP);
    const { unmount } = render(<UpdatePrompt />);
    await screen.findByRole("dialog", { name: "updatePrompt.title" });

    unmount();

    expect(dismissUpdate).not.toHaveBeenCalled();
  });

  /**
   * Given an install that failed,
   * when the player tries again,
   * then the same version installs again.
   */
  it("installs the same version again when the player tries again", async () => {
    checkForUpdate.mockResolvedValue(IN_APP);
    installUpdate.mockRejectedValueOnce("be.error.update.installFailed");
    render(<UpdatePrompt />);
    fireEvent.click(await screen.findByRole("button", { name: "updatePrompt.install" }));

    fireEvent.click(await screen.findByRole("button", { name: "common.retry" }));

    expect(await screen.findByRole("status")).toHaveTextContent("updatePrompt.installing");
    expect(installUpdate).toHaveBeenCalledTimes(2);
    expect(installUpdate).toHaveBeenLastCalledWith("0.4.1");
  });

  /**
   * Given an update installed while a career opened, so the game did not restart under it,
   * when that is reported,
   * then the player reads that it is installed and starts next time, with no retry offered.
   */
  it("says an installed update starts next time when the restart was held", async () => {
    checkForUpdate.mockResolvedValue({ ...IN_APP, install_without_asking: true });
    installUpdate.mockRejectedValue("be.error.update.restartHeld");
    render(<UpdatePrompt />);

    expect(
      await screen.findByRole("heading", { name: "updatePrompt.installedTitle" }),
    ).toBeVisible();
    expect(screen.getByRole("dialog")).toHaveTextContent("resolved:be.error.update.restartHeld");
    expect(screen.queryByRole("button", { name: "common.retry" })).toBeNull();
  });
});
