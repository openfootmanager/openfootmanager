import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn();
const collectDiagnostics = vi.fn();
const reportUploadAvailable = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invoke(...args),
  isTauri: () => false,
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ save: vi.fn() }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("../../services/reportService", () => ({
  collectDiagnostics: () => collectDiagnostics(),
  exportReportBundle: vi.fn(),
  suggestedReportFileName: vi.fn(),
  discardPreparedReport: vi.fn().mockResolvedValue(undefined),
  redactReportFields: (values: string[]) => Promise.resolve(values),
  reportUploadAvailable: () => reportUploadAvailable(),
  uploadReportBundle: vi.fn(),
}));
vi.mock("../../lib/logger", () => ({ logError: vi.fn() }));
vi.mock("../../utils/backendI18n", () => ({
  resolveBackendError: (error: unknown) => String(error),
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

import { useSettingsStore } from "../../store/settingsStore";
import { ReportBugModal } from "./ReportBugModal";

const DIAGNOSTICS = {
  snapshot_id: "snap-1",
  app_version: "0.3.0",
  channel: "nightly",
  commit: "abc1234",
  build_date: "20261130",
  display_version: "0.3.0-nightly.20261130+abc1234",
  has_active_save: false,
  os: "linux",
  arch: "x86_64",
  webview_version: "2.50.1",
  log_directory: "~/.local/share/ofm/logs",
  crash_on_previous_run: false,
  log_files: [],
  save_bytes: null,
  unreadable_records: [],
  diagnostics_bytes: null,
  crash_record_bytes: null,
};

const freshStore = useSettingsStore.getState();

async function reachPreview() {
  render(<ReportBugModal onClose={vi.fn()} />);
  fireEvent.change(screen.getByLabelText(/reportBug\.whatHappened/), {
    target: { value: "It froze" },
  });
  fireEvent.change(screen.getByLabelText(/reportBug\.expected/), {
    target: { value: "It should start" },
  });
  fireEvent.click(screen.getByRole("button", { name: "reportBug.review" }));
  await screen.findByRole("heading", { name: "reportBug.previewTitle" });
}

describe("ReportBugModal with online features off", () => {
  beforeEach(() => {
    useSettingsStore.setState(freshStore, true);
    invoke.mockReset().mockResolvedValue(undefined);
    collectDiagnostics.mockReset().mockResolvedValue(DIAGNOSTICS);
    reportUploadAvailable.mockReset().mockResolvedValue(true);
  });

  /**
   * Given a player who has not turned online features on (the default)
   * When they open the bug report and reach the preview
   * Then the game does not ask OFMHub anything, offers no Send, and says why, with a one-tap way
   * to turn online features on for this report.
   */
  it("does not reach the hub, and offers to turn online features on", async () => {
    await reachPreview();

    expect(reportUploadAvailable).not.toHaveBeenCalled();
    expect(screen.queryByRole("checkbox", { name: /reportBug\.consentLabel/ })).toBeNull();
    expect(screen.getByText("reportBug.onlineOff")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "reportBug.turnOnline" })).toBeEnabled();
  });

  /**
   * Given the preview with online features off
   * When the player taps "turn on online features"
   * Then the setting is saved on, the game asks OFMHub whether it takes reports, and the
   * consent box to send from the game appears.
   */
  it("turns online features on from the dialog, then offers to send", async () => {
    await reachPreview();

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "reportBug.turnOnline" }));
    });

    expect(invoke).toHaveBeenCalledWith(
      "save_settings",
      expect.objectContaining({
        settings: expect.objectContaining({ online_features: true }),
      }),
    );
    await waitFor(() => expect(reportUploadAvailable).toHaveBeenCalledTimes(1));
    expect(
      await screen.findByRole("checkbox", { name: /reportBug\.consentLabel/ }),
    ).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "reportBug.turnOnline" })).toBeNull();
  });

  /**
   * Given a keyboard player on the preview, with the focus on "turn on online features"
   * When they activate it, and the button goes away
   * Then the focus lands on the dialog's heading rather than nowhere, and moves to the consent box
   * once OFMHub says it takes reports, so the next key press continues where the dialog went on.
   */
  it("keeps the keyboard focus in the dialog and moves it to the consent box", async () => {
    let hubAnswers: (available: boolean) => void = () => {};
    reportUploadAvailable.mockReturnValue(
      new Promise<boolean>((resolve) => {
        hubAnswers = resolve;
      }),
    );
    await reachPreview();
    const turnOnline = screen.getByRole("button", { name: "reportBug.turnOnline" });
    turnOnline.focus();

    await act(async () => {
      fireEvent.click(turnOnline);
    });

    expect(screen.getByRole("heading", { name: "reportBug.previewTitle" })).toHaveFocus();
    await act(async () => {
      hubAnswers(true);
    });
    expect(await screen.findByRole("checkbox", { name: /reportBug\.consentLabel/ })).toHaveFocus();
  });

  /**
   * Given a keyboard player who turns online features on while the preview is still being read
   * When OFMHub says it takes reports before the preview arrives, and then the preview arrives
   * Then the focus moves to the consent box once it can be ticked, not while it is still disabled
   *      and would refuse the focus (#1664 accessibility review)
   */
  it("moves the focus to the consent box once the preview lets it be ticked", async () => {
    let previewArrives: (report: typeof DIAGNOSTICS) => void = () => {};
    collectDiagnostics.mockReturnValue(
      new Promise((resolve) => {
        previewArrives = resolve;
      }),
    );
    await reachPreview();

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "reportBug.turnOnline" }));
    });
    const consent = await screen.findByRole("checkbox", { name: /reportBug\.consentLabel/ });
    expect(consent).toBeDisabled();

    await act(async () => {
      previewArrives(DIAGNOSTICS);
    });
    await waitFor(() => expect(consent).toBeEnabled());
    expect(consent).toHaveFocus();
  });
});
