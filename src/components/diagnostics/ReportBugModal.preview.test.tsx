import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const saveDialog = vi.fn();
const collectDiagnostics = vi.fn();
const exportReportBundle = vi.fn();
const redactReportFields = vi.fn();
const uploadReportBundle = vi.fn();

vi.mock("@tauri-apps/plugin-dialog", () => ({
  save: (...args: unknown[]) => saveDialog(...args),
}));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn().mockResolvedValue(undefined) }));
vi.mock("../../services/reportService", () => ({
  collectDiagnostics: () => collectDiagnostics(),
  exportReportBundle: (...args: unknown[]) => exportReportBundle(...args),
  suggestedReportFileName: () => Promise.resolve("ofm-report.zip"),
  discardPreparedReport: () => Promise.resolve(),
  redactReportFields: (values: string[]) => redactReportFields(values),
  reportUploadAvailable: () => Promise.resolve(true),
  uploadReportBundle: (...args: unknown[]) => uploadReportBundle(...args),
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
  log_files: [{ name: "app.log", bytes: 2048 }],
  save_bytes: null,
  unreadable_records: [],
  diagnostics_bytes: 2_000,
  crash_record_bytes: null,
};

const SUMMARY = {
  path: "/home/x/ofm-report.zip",
  bytes: 4096,
  log_files: ["app.log"],
  included_save: false,
  included_crash: false,
};

/** A promise the test settles when it chooses. */
function controlled<T>() {
  let resolve: (value: T) => void = () => {};
  let reject: (reason: unknown) => void = () => {};
  const promise = new Promise<T>((settle, fail) => {
    resolve = settle;
    reject = fail;
  });
  return { promise, resolve, reject };
}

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

const consentBox = () => screen.getByRole("checkbox", { name: /reportBug\.consentLabel/ });
const retryButton = () => screen.getByRole("button", { name: "common.retry" });
const saveInstead = () => screen.getByRole("button", { name: "reportBug.saveAndOpenInstead" });

describe("ReportBugModal's preview, before the player consents", () => {
  beforeEach(() => {
    useSettingsStore.setState({
      settings: { ...useSettingsStore.getState().settings, online_features: true },
    });
    collectDiagnostics.mockReset().mockResolvedValue(DIAGNOSTICS);
    exportReportBundle.mockReset().mockResolvedValue(SUMMARY);
    uploadReportBundle.mockReset().mockResolvedValue({ code: "OFM-7K2QX9DM", recorded: true });
    saveDialog.mockReset().mockResolvedValue("/home/x/ofm-report.zip");
    redactReportFields
      .mockReset()
      .mockImplementation((values: string[]) => Promise.resolve(values));
  });

  /**
   * Given the preview, with the file list shown but the size of what the player wrote not yet
   *      known
   * When the player looks for the consent box
   * Then it is disabled until that size arrives, and enabled once it has (#1664 review): consent
   *      is to every size on the screen
   */
  it("takes consent only once the size of what the player wrote is shown", async () => {
    const sized = controlled<string[]>();
    redactReportFields.mockReturnValue(sized.promise);
    await reachPreview();
    await waitFor(() => expect(collectDiagnostics).toHaveBeenCalled());
    await screen.findByText("app.log");

    expect(consentBox()).toBeDisabled();
    expect(screen.getByRole("status")).toHaveTextContent("reportBug.previewReading");

    await act(async () => {
      sized.resolve(["It froze"]);
    });
    expect(consentBox()).toBeEnabled();
    expect(screen.queryByText("reportBug.previewReading")).not.toBeInTheDocument();
  });

  /**
   * Given the preview, where the size of what the player wrote could not be read, with the focus
   *      on Retry
   * When the player presses it, and the failure and its button go
   * Then the focus lands on the dialog's heading rather than nowhere (#1664 accessibility review)
   */
  it("keeps the focus in the dialog when Retry goes", async () => {
    redactReportFields.mockRejectedValueOnce(new Error("no backend"));
    await reachPreview();
    await screen.findByText("reportBug.previewFailed");
    retryButton().focus();

    fireEvent.click(retryButton());

    await waitFor(() => expect(screen.queryByText("reportBug.previewFailed")).toBeNull());
    expect(screen.getByRole("heading", { name: "reportBug.previewTitle" })).toHaveFocus();
  });

  /**
   * Given the preview, where the size of what the player wrote could not be read
   * When the player presses Retry and the second attempt answers
   * Then the failure says so, consent waits, and after the retry the consent box is offered
   */
  it("retries a size that could not be read, then takes consent", async () => {
    redactReportFields.mockRejectedValueOnce(new Error("no backend"));
    await reachPreview();

    expect(await screen.findByText("reportBug.previewFailed")).toBeInTheDocument();
    expect(consentBox()).toBeDisabled();

    fireEvent.click(retryButton());

    await waitFor(() => expect(consentBox()).toBeEnabled());
    expect(redactReportFields).toHaveBeenCalledTimes(2);
    expect(screen.queryByText("reportBug.previewFailed")).not.toBeInTheDocument();
  });

  /**
   * Given the preview, where the diagnostics could not be read, so the backend holds no report
   *      to send
   * When the player looks at the actions, then presses Retry and the diagnostics arrive
   * Then nothing could be saved or sent before, and after the retry the bundle is written from
   *      the preview the backend now holds, by its id
   */
  it("saves nothing until the preview is held, then saves that one", async () => {
    collectDiagnostics.mockRejectedValueOnce(new Error("no backend"));
    await reachPreview();

    expect(await screen.findByText("reportBug.previewFailed")).toBeInTheDocument();
    expect(saveInstead()).toBeDisabled();
    expect(consentBox()).toBeDisabled();

    fireEvent.click(retryButton());
    await waitFor(() => expect(saveInstead()).toBeEnabled());
    fireEvent.click(saveInstead());

    await waitFor(() =>
      expect(exportReportBundle).toHaveBeenCalledWith(
        "snap-1",
        "/home/x/ofm-report.zip",
        expect.stringContaining("It froze"),
        false,
      ),
    );
    expect(collectDiagnostics).toHaveBeenCalledTimes(2);
  });
});
