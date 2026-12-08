import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const channelSwitchPlan = vi.fn();
const openUrl = vi.fn();
const logError = vi.fn();

vi.mock("../services/channelSwitchService", () => ({
  channelSwitchPlan: () => channelSwitchPlan(),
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

async function openTheSwitch(action: string) {
  fireEvent.click(await screen.findByRole("button", { name: action }));
  return screen.findByRole("dialog");
}

describe("ChannelSwitchSetting", () => {
  beforeEach(() => {
    channelSwitchPlan.mockReset().mockResolvedValue(STABLE_ON_LINUX);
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
    expect(dialog).toHaveAccessibleDescription("channelSwitch.toNightlyWarning");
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
    expect(dialog).toHaveAccessibleDescription("channelSwitch.toStableWarning");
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
});
