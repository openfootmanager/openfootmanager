import { render, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { DiagnosticsReport } from "../../services/reportService";
import { formatBytes } from "./ReportBugModal.helpers";
import { ReportPreviewStep } from "./ReportPreviewStep";

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "ru" } }),
}));

const DIAGNOSTICS: DiagnosticsReport = {
  snapshot_id: "snap-1",
  app_version: "0.3.0",
  os: "linux",
  arch: "x86_64",
  webview_version: "2.50.1",
  log_directory: "/logs",
  crash_on_previous_run: false,
  has_active_save: true,
  log_files: [],
  save_bytes: 1_468_006,
  unreadable_records: [],
  diagnostics_bytes: 3 * 1024,
  crash_record_bytes: null,
  channel: "nightly",
  commit: "abc1234",
  build_date: "20261130",
  display_version: "0.3.0-nightly.20261130+abc1234",
};

function renderStep(overrides: Partial<React.ComponentProps<typeof ReportPreviewStep>> = {}) {
  return render(
    <ReportPreviewStep
      diagnostics={DIAGNOSTICS}
      careerLine=""
      reportBytes={null}
      resolution=""
      logBytes={null}
      canAttachSave
      includeSave={false}
      onIncludeSaveChange={vi.fn()}
      busy={false}
      canUpload={false}
      consent={false}
      canConsent={false}
      onConsentChange={vi.fn()}
      failure={null}
      failureKind={null}
      failureDetail={null}
      {...overrides}
    />,
  );
}

describe("ReportPreviewStep", () => {
  /**
   * Given the diagnostics of a nightly build,
   * when the preview lists what the report carries,
   * then the setup row names the build by the version the report sends: channel, date, commit.
   */
  it("names the build the report comes from", () => {
    renderStep();

    expect(screen.getByText(/v0\.3\.0-nightly\.20261130\+abc1234/)).toBeInTheDocument();
  });

  /**
   * Given the UI language is Russian and a save could be attached
   * When the preview offers the save
   * Then its size reads in Russian.
   */
  it("shows the save size in the UI language", () => {
    renderStep();

    expect(screen.getByText("1,4 МБ")).toBeInTheDocument();
  });

  /**
   * Given the UI language is Russian and the logs total two megabytes
   * When the preview lists the logs
   * Then the total reads in Russian.
   */
  it("shows the logs size in the UI language", () => {
    renderStep({ canAttachSave: false, logBytes: 2 * 1024 * 1024 });

    expect(screen.getByText("2,0 МБ")).toBeInTheDocument();
  });

  /**
   * Given an upload refused with a reason from the server
   * When the preview shows the failure
   * Then the reason sits in a collapsed "Technical details" line, verbatim
   */
  it("shows the server's reason under a collapsible technical-details line", () => {
    const detail = 'HTTP 422 · invalid · bundle: Entry "report.md" has a disallowed file type';
    renderStep({
      failure: "The report was refused.",
      failureKind: "rejected",
      failureDetail: detail,
    });

    const summary = screen.getByText("reportBug.technicalDetails");
    expect(summary.closest("details")).not.toHaveAttribute("open");
    expect(screen.getByText(detail)).toBeInTheDocument();
  });

  /**
   * Given a failure the server said nothing about
   * When the preview shows it
   * Then there is no technical-details line
   */
  it("shows no technical details when there are none", () => {
    renderStep({ failure: "No connection.", failureKind: "unreachable" });

    expect(screen.queryByText("reportBug.technicalDetails")).not.toBeInTheDocument();
  });

  /** The size shown on the row whose title is `name`. */
  function sizeOfRow(name: string): string | null {
    const row = screen.getByText(name).closest("[data-preview-row]");
    if (!(row instanceof HTMLElement)) return null;
    return row.querySelector("[data-preview-size-value]")?.textContent ?? null;
  }

  /** The value listed under `label` on the preview, or null when it is not listed. */
  function factValue(label: string): string | null {
    const term = screen.queryAllByRole("term").find((element) => element.textContent === label);
    const pair = term?.parentElement;
    return pair ? within(pair).getByRole("definition").textContent : null;
  }

  /**
   * Given the sizes of what the player wrote, of the diagnostics and of a crash record, as the
   * bundle packs them
   * When the preview lists those files
   * Then each row shows its own size, in the UI language: the preview is the consent step, and a
   * row with no size is not consent to it (#569)
   */
  it("sizes every file it lists", () => {
    renderStep({
      reportBytes: 700,
      diagnostics: { ...DIAGNOSTICS, crash_on_previous_run: true, crash_record_bytes: 5 * 1024 },
    });

    expect(sizeOfRow("reportBug.itemWhatYouWrote")).toBe(formatBytes(700, "ru"));
    expect(sizeOfRow("reportBug.itemSetup")).toBe(formatBytes(3 * 1024, "ru"));
    expect(sizeOfRow("reportBug.itemCrash")).toBe(formatBytes(5 * 1024, "ru"));
  });

  /**
   * Given a preview with a size on several rows
   * When a screen reader reads each row
   * Then every size is announced as a size, not as one more bare number after the row's files
   */
  it("names every size it shows for a screen reader", () => {
    renderStep({
      reportBytes: 700,
      diagnostics: { ...DIAGNOSTICS, crash_on_previous_run: true, crash_record_bytes: 5 * 1024 },
    });

    const sizes = Array.from(document.querySelectorAll<HTMLElement>("[data-preview-size]"));
    expect(sizes.length).toBeGreaterThanOrEqual(3);
    for (const size of sizes) {
      expect(within(size).getByText("reportBug.sizeLabel")).toHaveClass("sr-only");
    }
  });

  /**
   * Given the screen the issue form will be told about
   * When the preview lists the setup
   * Then it names that resolution, because it leaves with the form
   */
  it("shows the screen resolution the form will carry", () => {
    renderStep({ resolution: "1920x1080" });

    expect(factValue("reportBug.detailScreen")).toBe("1920x1080");
  });

  /**
   * Given the log folder the diagnostics carry, already redacted
   * When the preview lists the logs
   * Then it shows that folder as it leaves
   */
  it("shows the log folder the diagnostics carry", () => {
    renderStep({ diagnostics: { ...DIAGNOSTICS, log_directory: "~/.local/share/ofm/logs" } });

    expect(factValue("reportBug.detailLogFolder")).toBe("~/.local/share/ofm/logs");
  });

  /**
   * Given a save with two records that did not read when it was loaded, one in a row whose id the
   * redactor has already shortened
   * When the preview lists the setup
   * Then it lists each by the table, row and column the diagnostics send, under one label: the
   *      report carries every location, so the consent screen shows every one (#1664 review)
   */
  it("lists each save record that did not read, by where it is", () => {
    renderStep({
      diagnostics: {
        ...DIAGNOSTICS,
        unreadable_records: [
          { table: "players", row_id: "p1", column: "career" },
          { table: "teams", row_id: "~/club-7", column: "finance_history" },
        ],
      },
    });

    const list = screen.getByRole("list", { name: "reportBug.detailUnreadableRecords" });
    expect(
      within(list)
        .getAllByRole("listitem")
        .map((item) => item.textContent),
    ).toEqual(["players · p1 · career", "teams · ~/club-7 · finance_history"]);
  });

  /**
   * Given the preview of a report whose text could not be sized, or whose diagnostics could not
   *      be read
   * When it is shown
   * Then it says so, and its retry asks again
   */
  it("says when part of the preview could not be read, and retries it", () => {
    const onRetryPreview = vi.fn();
    renderStep({ previewFailed: true, onRetryPreview });

    expect(screen.getByRole("alert")).toHaveTextContent("reportBug.previewFailed");
    within(screen.getByRole("alert")).getByRole("button", { name: "common.retry" }).click();
    expect(onRetryPreview).toHaveBeenCalledTimes(1);
  });

  /**
   * Given a preview that read in full
   * When it is shown
   * Then there is no failure and no retry
   */
  it("offers no retry when the preview read in full", () => {
    renderStep();

    expect(screen.queryByText("reportBug.previewFailed")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "common.retry" })).not.toBeInTheDocument();
  });

  /**
   * Given a save whose records all read
   * When the preview lists the setup
   * Then it says nothing about unreadable records
   */
  it("lists no unreadable records when there are none", () => {
    renderStep();

    expect(screen.queryByText("reportBug.detailUnreadableRecords")).not.toBeInTheDocument();
    expect(screen.queryByText("0")).not.toBeInTheDocument();
  });
});
