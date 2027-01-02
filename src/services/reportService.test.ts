import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";

import type { CrashNotice } from "../store/generated/CrashNotice";
import {
  type BundleSummary,
  type DiagnosticsReport,
  type SubmittedReport,
  collectDiagnostics,
  crashNotice,
  discardPreparedReport,
  dismissCrashNotice,
  exportReportBundle,
  listSubmittedReports,
  reportUploadAvailable,
  suggestedReportFileName,
  uploadReportBundle,
} from "./reportService";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

const mockedInvoke = vi.mocked(invoke);

const DIAGNOSTICS: DiagnosticsReport = {
  snapshot_id: "snap-1",
  app_version: "0.3.0",
  os: "linux",
  arch: "x86_64",
  webview_version: "2.50.1",
  log_directory: "~/.local/share/ofm/logs",
  crash_on_previous_run: false,
  has_active_save: true,
  log_files: [{ name: "app.log", bytes: 1_468_006 }],
  save_bytes: 12 * 1024 * 1024,
  unreadable_records: [],
  diagnostics_bytes: null,
  crash_record_bytes: null,
  channel: "nightly",
  commit: "abc1234",
  build_date: "20261130",
  display_version: "0.3.0-nightly.20261130+abc1234",
};

const SUMMARY: BundleSummary = {
  path: "/home/x/ofm-report.zip",
  bytes: 1_468_006,
  log_files: ["app.log"],
  included_save: true,
  included_crash: false,
};

describe("reportService", () => {
  beforeEach(() => {
    mockedInvoke.mockReset();
  });

  it("asks the backend what this machine is", async () => {
    mockedInvoke.mockResolvedValueOnce(DIAGNOSTICS);

    await expect(collectDiagnostics()).resolves.toBe(DIAGNOSTICS);

    expect(mockedInvoke).toHaveBeenCalledWith("collect_diagnostics");
  });

  it("asks the backend for the dated file name", async () => {
    mockedInvoke.mockResolvedValueOnce("ofm-report-2026-09-29.zip");

    await expect(suggestedReportFileName()).resolves.toBe("ofm-report-2026-09-29.zip");

    expect(mockedInvoke).toHaveBeenCalledWith("suggested_report_file_name");
  });

  it("passes the export arguments under the names the command expects", async () => {
    // Tauri matches arguments by name, and a mismatch is not a compile error on either side: the
    // command simply receives a default. `include_save` defaulting to false would write a bundle
    // without the save the player ticked, and `report_text` defaulting to empty would drop what
    // they wrote — both silently. The exact object is the assertion, so a renamed key fails here
    // rather than in front of a player.
    mockedInvoke.mockResolvedValueOnce(SUMMARY);

    await expect(
      exportReportBundle("snap-1", "/home/x/ofm-report.zip", "It froze on the team screen", true),
    ).resolves.toBe(SUMMARY);

    expect(mockedInvoke).toHaveBeenCalledWith("export_report_bundle", {
      snapshotId: "snap-1",
      outputPath: "/home/x/ofm-report.zip",
      reportText: "It froze on the team screen",
      includeSave: true,
    });
  });

  it("does not turn an unticked save into a ticked one", async () => {
    mockedInvoke.mockResolvedValueOnce({ ...SUMMARY, included_save: false });

    await exportReportBundle("snap-1", "/home/x/ofm-report.zip", "", false);

    expect(mockedInvoke).toHaveBeenCalledWith("export_report_bundle", {
      snapshotId: "snap-1",
      outputPath: "/home/x/ofm-report.zip",
      reportText: "",
      includeSave: false,
    });
  });

  it("lets a failed export reach the caller", async () => {
    // The modal keeps the player on the preview with everything they typed when this rejects, so
    // swallowing it here would look like a report that was written and was not.
    mockedInvoke.mockRejectedValueOnce("be.error.report.bundleFailed");

    await expect(exportReportBundle("snap-1", "/home/x/ofm-report.zip", "", false)).rejects.toBe(
      "be.error.report.bundleFailed",
    );
  });

  /**
   * Given a player who reviewed the files, ticked consent and chose to send their save,
   * when the upload is requested,
   * then the command receives every choice under the name it expects, consent included.
   */
  it("passes the upload choices under the names the command expects", async () => {
    // Same failure mode as the export: a misnamed `consent` arrives as `false` and the upload is
    // refused; a misnamed `includeSave` silently sends no save the player chose.
    mockedInvoke.mockResolvedValueOnce({ code: "7K2M9Q4R", recorded: true });

    const fields = {
      what_happened: "It froze",
      expected: "Not to",
      steps: "",
      frequency: "once",
      game_context: "",
      locale: "en",
    };

    await expect(uploadReportBundle("snap-1", "It froze", fields, true, true)).resolves.toEqual({
      code: "7K2M9Q4R",
      recorded: true,
    });

    expect(mockedInvoke).toHaveBeenCalledWith("upload_report_bundle", {
      request: {
        snapshotId: "snap-1",
        reportText: "It froze",
        fields,
        includeSave: true,
        consent: true,
        screenshotPaths: [],
        packagePaths: [],
      },
    });
  });

  /**
   * Given a server that refuses the report,
   * when the upload is requested,
   * then the translation key reaches the caller, which offers the GitHub form.
   */
  it("lets a failed upload reach the caller", async () => {
    const failure = {
      kind: "rateLimited",
      key: "be.error.report.upload.rateLimited",
      retry_after_seconds: 120,
    };
    mockedInvoke.mockRejectedValueOnce(failure);

    await expect(
      uploadReportBundle(
        "snap-1",
        "",
        {
          what_happened: "",
          expected: "",
          steps: "",
          frequency: "once",
          game_context: "",
          locale: "en",
        },
        false,
        true,
      ),
    ).rejects.toBe(failure);
  });

  /**
   * Given a build with or without a server,
   * when the modal asks whether it can upload,
   * then the backend's answer is passed through.
   */
  it("asks the backend whether this build can upload", async () => {
    mockedInvoke.mockResolvedValueOnce(false);

    await expect(reportUploadAvailable()).resolves.toBe(false);

    expect(mockedInvoke).toHaveBeenCalledWith("report_upload_available");
  });

  /**
   * Given reports this install has sent,
   * when Settings lists them,
   * then they come from the backend's reports.json, as given.
   */
  it("lists the reports this install has sent", async () => {
    const reports: SubmittedReport[] = [
      {
        code: "7K2M9Q4R",
        submitted_at: "2026-10-03T12:00:00+00:00",
        included_save: false,
        app_version: "0.3.0",
        id: "e",
        unconfirmed: false,
      },
    ];
    mockedInvoke.mockResolvedValueOnce(reports);

    await expect(listSubmittedReports()).resolves.toBe(reports);

    expect(mockedInvoke).toHaveBeenCalledWith("list_submitted_reports");
  });

  /**
   * Given a crash held from the last session,
   * when the main menu asks whether to offer a report,
   * then the notice comes back as the backend gives it.
   */
  it("asks the backend for the crash to offer a report for", async () => {
    const notice: CrashNotice = {
      occurred_at: "2026-10-02T21:14:00+00:00",
      app_version: "0.3.0",
      message: "index out of bounds",
    };
    mockedInvoke.mockResolvedValueOnce(notice);

    await expect(crashNotice()).resolves.toBe(notice);

    expect(mockedInvoke).toHaveBeenCalledWith("crash_notice");
  });

  /**
   * Given a player who answered the crash prompt,
   * when the answer is recorded,
   * then the backend is told, so it is not offered again this launch.
   */
  it("tells the backend the crash prompt was answered", async () => {
    mockedInvoke.mockResolvedValueOnce(null);

    await dismissCrashNotice();

    expect(mockedInvoke).toHaveBeenCalledWith("dismiss_crash_notice");
  });

  /**
   * Given a dialog that showed a preview, and one closed before its preview arrived
   * When each is closed
   * Then the backend is told which preview to drop, under the name the command expects, or none
   */
  it("names the preview a closing dialog showed", async () => {
    mockedInvoke.mockResolvedValue(undefined);

    await discardPreparedReport("snap-1");
    await discardPreparedReport(null);

    expect(mockedInvoke).toHaveBeenNthCalledWith(1, "discard_prepared_report", {
      snapshotId: "snap-1",
    });
    expect(mockedInvoke).toHaveBeenNthCalledWith(2, "discard_prepared_report", {
      snapshotId: null,
    });
  });
});
