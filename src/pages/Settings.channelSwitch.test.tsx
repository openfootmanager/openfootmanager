import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const channelSwitchPlan = vi.fn();
const switchChannel = vi.fn();
const openUrl = vi.fn();
const logError = vi.fn();

vi.mock("../services/channelSwitchService", () => ({
  channelSwitchPlan: () => channelSwitchPlan(),
  switchChannel: () => switchChannel(),
}));
vi.mock("../utils/backendI18n", () => ({
  resolveBackendError: (error: unknown) => `resolved:${String(error)}`,
}));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: (url: string) => openUrl(url) }));
vi.mock("../lib/logger", () => ({ logError: (message: string) => logError(message) }));
vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) =>
      options ? `${key} ${JSON.stringify(options)}` : key,
    i18n: { language: "en" },
  }),
}));

import { ChannelSwitchSetting } from "./Settings.channelSwitch";

const NIGHTLY_PAGE = "https://github.com/openfootmanager/openfootmanager/releases";
const STABLE_PAGE = "https://github.com/openfootmanager/openfootmanager/releases/latest";
const STABLE_ON_LINUX = { target: "nightly", route: "download_page", download_page: NIGHTLY_PAGE };
const NIGHTLY_ON_LINUX = { target: "stable", route: "download_page", download_page: STABLE_PAGE };
const STABLE_ON_WINDOWS = { target: "nightly", route: "installer", download_page: NIGHTLY_PAGE };
const STABLE_ON_MAC = { target: "nightly", route: "app_beside", download_page: NIGHTLY_PAGE };
const NIGHTLY_ON_WINDOWS = { target: "stable", route: "installer", download_page: STABLE_PAGE };

async function openTheSwitch(action: string) {
  fireEvent.click(await screen.findByRole("button", { name: action }));
  return screen.findByRole("dialog");
}

describe("ChannelSwitchSetting", () => {
  beforeEach(() => {
    channelSwitchPlan.mockReset().mockResolvedValue(STABLE_ON_LINUX);
    switchChannel.mockReset().mockResolvedValue("installer_started");
    openUrl.mockReset().mockResolvedValue(undefined);
    logError.mockReset();
  });

  /**
   * Given a stable build
   * When Settings opens
   * Then it offers to try the nightly.
   */
  it("offers the nightly to a stable build", async () => {
    render(<ChannelSwitchSetting />);

    expect(await screen.findByText("channelSwitch.toNightlyLabel")).toBeVisible();
    expect(screen.getByText("channelSwitch.toNightlyDesc")).toBeVisible();
    expect(screen.getByRole("button", { name: "channelSwitch.toNightlyAction" })).toBeEnabled();
  });

  /**
   * Given a nightly
   * When Settings opens
   * Then it offers to go back to the stable release, not the nightly.
   */
  it("offers the stable release to a nightly", async () => {
    channelSwitchPlan.mockResolvedValue(NIGHTLY_ON_LINUX);
    render(<ChannelSwitchSetting />);

    expect(await screen.findByText("channelSwitch.toStableLabel")).toBeVisible();
    expect(screen.getByRole("button", { name: "channelSwitch.toStableAction" })).toBeEnabled();
    expect(screen.queryByText("channelSwitch.toNightlyLabel")).toBeNull();
  });

  /**
   * Given a stable build
   * When the player chooses the nightly
   * Then a dialog warns that the nightly is unstable before anything happens, and nothing is opened.
   */
  it("warns before a switch to the nightly", async () => {
    render(<ChannelSwitchSetting />);

    const dialog = await openTheSwitch("channelSwitch.toNightlyAction");

    expect(dialog).toHaveAccessibleName("channelSwitch.toNightlyTitle");
    expect(dialog).toHaveAccessibleDescription(
      "channelSwitch.toNightlyWarning channelSwitch.savesFollow",
    );
    expect(openUrl).not.toHaveBeenCalled();
  });

  /**
   * Given a nightly
   * When the player chooses the stable release
   * Then the dialog warns that the nightly's careers may not open in it.
   */
  it("warns before a switch back to stable", async () => {
    channelSwitchPlan.mockResolvedValue(NIGHTLY_ON_LINUX);
    render(<ChannelSwitchSetting />);

    const dialog = await openTheSwitch("channelSwitch.toStableAction");

    expect(dialog).toHaveAccessibleName("channelSwitch.toStableTitle");
    expect(dialog).toHaveAccessibleDescription(
      "channelSwitch.toStableWarning channelSwitch.savesFollow",
    );
  });

  /**
   * Given either build, about to switch to the other
   * When the player reads the warning
   * Then it also says their careers stay here and the other version can copy them, so the
   * player knows the switch does not leave them behind.
   */
  it("says the careers can follow before a switch", async () => {
    render(<ChannelSwitchSetting />);

    const dialog = await openTheSwitch("channelSwitch.toNightlyAction");

    expect(within(dialog).getByText("channelSwitch.savesFollow")).toBeVisible();
  });

  /**
   * Given the switch dialog open
   * When the player cancels, by the button or Escape
   * Then it closes and nothing is opened.
   */
  it("changes nothing when the player cancels", async () => {
    render(<ChannelSwitchSetting />);

    await openTheSwitch("channelSwitch.toNightlyAction");
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    expect(screen.queryByRole("dialog")).toBeNull();

    await openTheSwitch("channelSwitch.toNightlyAction");
    fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(openUrl).not.toHaveBeenCalled();
  });

  /**
   * Given a build that switches by the download page (a Linux install)
   * When the player confirms
   * Then the other channel's download page opens in the browser, and the dialog closes.
   */
  it("opens the other channel's download page", async () => {
    render(<ChannelSwitchSetting />);

    await openTheSwitch("channelSwitch.toNightlyAction");
    fireEvent.click(screen.getByRole("button", { name: "updatePrompt.openDownloadPage" }));

    await waitFor(() => expect(openUrl).toHaveBeenCalledWith(NIGHTLY_PAGE));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  /**
   * Given a browser that cannot be opened
   * When the player confirms
   * Then the dialog stays, and says where the page is.
   */
  it("says where the page is when the browser cannot open", async () => {
    openUrl.mockRejectedValue(new Error("no browser"));
    render(<ChannelSwitchSetting />);

    await openTheSwitch("channelSwitch.toNightlyAction");
    fireEvent.click(screen.getByRole("button", { name: "updatePrompt.openDownloadPage" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      `updatePrompt.openFailed ${JSON.stringify({ url: NIGHTLY_PAGE })}`,
    );
    expect(screen.getByRole("dialog")).toBeVisible();
    expect(logError).toHaveBeenCalled();
  });

  /**
   * Given a backend that cannot say where a switch goes
   * When Settings opens
   * Then there is no entry, and the failure is logged.
   */
  it("shows no entry when the plan cannot be read", async () => {
    channelSwitchPlan.mockRejectedValue(new Error("no backend"));
    const { container } = render(<ChannelSwitchSetting />);

    await waitFor(() => expect(logError).toHaveBeenCalled());
    expect(container).toBeEmptyDOMElement();
  });

  /** Confirm a switch on a build that installs the other one itself. */
  async function confirmInstall(plan: unknown, options?: { reactStrictMode: boolean }) {
    channelSwitchPlan.mockResolvedValue(plan);
    render(<ChannelSwitchSetting />, options);
    const action =
      (plan as { target: string }).target === "nightly"
        ? "channelSwitch.toNightlyAction"
        : "channelSwitch.toStableAction";
    await openTheSwitch(action);
    fireEvent.click(screen.getByRole("button", { name: "channelSwitch.install" }));
  }

  /**
   * Given a stable build on Windows
   * When the player confirms the switch
   * Then the switch runs once, and the dialog says the nightly's installer is open and this game
   *      runs on.
   */
  it("starts the other build's installer on Windows", async () => {
    await confirmInstall(STABLE_ON_WINDOWS);

    expect(await screen.findByText("channelSwitch.installerStarted")).toBeVisible();
    expect(switchChannel).toHaveBeenCalledTimes(1);
    expect(openUrl).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "common.close" }));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  /**
   * Given a stable build on macOS
   * When the switch puts the nightly's app beside this one
   * Then the dialog says where it is.
   */
  it("says where the other app is on macOS", async () => {
    switchChannel.mockResolvedValueOnce("installed_beside");
    await confirmInstall(STABLE_ON_MAC);
    expect(await screen.findByText("channelSwitch.installedBeside")).toBeVisible();
  });

  /**
   * Given a stable build on macOS whose folder already holds the nightly's app
   * When the player switches
   * Then the dialog says it was already there, and nothing was replaced.
   */
  it("says the other app was already there on macOS", async () => {
    switchChannel.mockResolvedValueOnce("already_installed");
    await confirmInstall(STABLE_ON_MAC);
    expect(await screen.findByText("channelSwitch.alreadyInstalled")).toBeVisible();
  });

  /**
   * Given nothing on the other channel's feed yet
   * When the player switches to the nightly, or back to stable
   * Then the dialog says so for that direction, and offers the download page.
   */
  it("offers the download page when there is nothing to install yet", async () => {
    switchChannel.mockResolvedValueOnce("unavailable");
    await confirmInstall(STABLE_ON_WINDOWS);

    expect(await screen.findByText("channelSwitch.noNightlyYet")).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: "updatePrompt.openDownloadPage" }));
    await waitFor(() => expect(openUrl).toHaveBeenCalledWith(NIGHTLY_PAGE));
  });

  /**
   * Given a nightly on Windows, and no release on the stable feed newer than it
   * When the player switches back to stable
   * Then the dialog says no newer stable version exists yet, not that there is none at all.
   */
  it("says when no stable version is newer than this nightly", async () => {
    switchChannel.mockResolvedValueOnce("unavailable");
    await confirmInstall(NIGHTLY_ON_WINDOWS);

    expect(await screen.findByText("channelSwitch.noNewerStableYet")).toBeVisible();
  });

  /**
   * Given a switch that fails (the download, the signature, the placement, or online features off)
   * When the player confirms
   * Then the dialog announces the reason and offers the download page.
   */
  it("explains a failed switch and offers the download page", async () => {
    switchChannel.mockRejectedValueOnce("be.error.channelSwitch.failed");
    await confirmInstall(STABLE_ON_WINDOWS);

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "resolved:be.error.channelSwitch.failed",
    );
    fireEvent.click(screen.getByRole("button", { name: "updatePrompt.openDownloadPage" }));
    await waitFor(() => expect(openUrl).toHaveBeenCalledWith(NIGHTLY_PAGE));
  });

  /**
   * Given a switch still downloading
   * When the player presses Escape
   * Then the dialog stays, says it is working, and has no button: none to start a second switch,
   *      none to close it mid-download.
   */
  it("holds the dialog while the switch runs", async () => {
    switchChannel.mockReturnValueOnce(new Promise(() => undefined));
    await confirmInstall(STABLE_ON_WINDOWS);

    expect(await screen.findByRole("status")).toHaveTextContent("channelSwitch.switching");
    fireEvent.keyDown(window, { key: "Escape" });
    const dialog = screen.getByRole("dialog");
    expect(dialog).toBeVisible();
    expect(within(dialog).queryAllByRole("button")).toEqual([]);
  });

  /**
   * Given React's strict mode, which runs effects twice
   * When the player confirms once
   * Then one switch runs.
   */
  it("runs one switch per confirmation under strict mode", async () => {
    await confirmInstall(STABLE_ON_WINDOWS, { reactStrictMode: true });

    expect(await screen.findByText("channelSwitch.installerStarted")).toBeVisible();
    expect(switchChannel).toHaveBeenCalledTimes(1);
  });

  /**
   * Given the switch dialog
   * When each step replaces the buttons the player pressed (switching, then its outcome)
   * Then focus moves to the dialog's heading, so it is not lost and a screen reader starts there.
   */
  it("moves focus to the heading at each step", async () => {
    let finish: (outcome: string) => void = () => undefined;
    switchChannel.mockReturnValueOnce(
      new Promise((resolve) => {
        finish = resolve;
      }),
    );
    await confirmInstall(STABLE_ON_WINDOWS);
    const heading = screen.getByRole("heading", { name: "channelSwitch.toNightlyTitle" });

    await waitFor(() => expect(heading).toHaveFocus());
    heading.blur();
    finish("installer_started");

    expect(await screen.findByText("channelSwitch.installerStarted")).toBeVisible();
    await waitFor(() => expect(heading).toHaveFocus());
  });
});
