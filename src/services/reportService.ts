import { invoke } from "@tauri-apps/api/core";

/** One log file the report would carry. */
export interface LogFileSummary {
  name: string;
  bytes: number;
}

/** A save record that did not read when the save was loaded: where it is, never its text. */
export interface UnreadableCell {
  table: string;
  row_id: string;
  column: string;
}

/** What the backend knows about this build and this machine, as the preview shows it. */
export interface DiagnosticsReport {
  /**
   * Names the report this preview shows, which the backend holds: the export and the upload send
   * that one, so what leaves is what was on screen (#569).
   */
  snapshot_id: string;
  app_version: string;
  os: string;
  arch: string;
  webview_version: string;
  log_directory: string;
  crash_on_previous_run: boolean;
  has_active_save: boolean;
  /** The logs this report would carry, newest first — chosen by the same code the export uses. */
  log_files: LogFileSummary[];
  /** Size of the save the tick box would attach, when there is one. */
  save_bytes: number | null;
  /** Save records that did not read on load, by location; `diagnostics.json` lists them. */
  unreadable_records: UnreadableCell[];
  /** `diagnostics.json` as the bundle packs it (#569). */
  diagnostics_bytes: number | null;
  /** `last-crash.json` as the bundle packs it; null when the last run ended cleanly. */
  crash_record_bytes: number | null;
  /** `stable`, `nightly`, or `dev` for a local build (#1487). */
  channel: string;
  /** The build's commit, seven characters, when the workflow said. */
  commit: string | null;
  /** `YYYYMMDD`, when the workflow said. */
  build_date: string | null;
  /** `0.3.0-nightly.20261130+abc1234` for a nightly, the bare semver for a stable release. */
  display_version: string;
}

/** What actually went into the bundle, for the preview and the confirmation. */
export interface BundleSummary {
  path: string;
  bytes: number;
  log_files: string[];
  included_save: boolean;
  included_crash: boolean;
}

export function collectDiagnostics(): Promise<DiagnosticsReport> {
  return invoke<DiagnosticsReport>("collect_diagnostics");
}

/**
 * Redact free text through the backend, for anything that leaves outside the bundle.
 *
 * The prefilled issue URL is the case that matters: it reaches GitHub and the browser's history,
 * and neither can be taken back.
 */
export function redactReportFields(values: string[]): Promise<string[]> {
  return invoke<string[]>("redact_report_fields", { values });
}

export function suggestedReportFileName(): Promise<string> {
  return invoke<string>("suggested_report_file_name");
}

export function exportReportBundle(
  snapshotId: string,
  outputPath: string,
  reportText: string,
  includeSave: boolean,
): Promise<BundleSummary> {
  return invoke<BundleSummary>("export_report_bundle", {
    snapshotId,
    outputPath,
    reportText,
    includeSave,
  });
}

export interface UploadReceipt {
  /** `OFM-` and eight Crockford Base32 characters: an identifier to quote, not a password. */
  code: string;
  /** When false the code is not in the "Your reports" list, so the player should note it. */
  recorded: boolean;
}

export interface ReportFields {
  what_happened: string;
  expected: string;
  steps: string;
  /** The frequency choice's key, not its translated label. */
  frequency: string;
  game_context: string;
  locale: string;
}

/**
 * Mirrors `UploadFailureKind` in `src-tauri/src/report/hub.rs`, in camelCase. The array is the one
 * list the type is derived from, so a test can check it against the Rust enum.
 */
export const UPLOAD_FAILURE_KINDS = [
  "prepareFailed",
  "consentRequired",
  "notConfigured",
  "disabled",
  "tooLarge",
  "tooManyFiles",
  "rateLimited",
  "capacity",
  "imagesUnavailable",
  "rejected",
  "serverError",
  "unreachable",
  "unconfirmed",
  "attachmentsUnavailable",
  "alreadySending",
  "other",
] as const;

export type UploadFailureKind = (typeof UPLOAD_FAILURE_KINDS)[number];

/** What the backend rejects an upload with: a `kind` to branch on, and the key to translate. */
export interface UploadFailure {
  kind: UploadFailureKind;
  key: string;
  retry_after_seconds: number | null;
  /** What the server said, on one line (`HTTP 422 · invalid · bundle: ...`). English; shown verbatim. */
  detail: string | null;
}

export interface SubmittedReport {
  code: string;
  /** RFC 3339, UTC. */
  submitted_at: string;
  included_save: boolean;
  app_version: string;
  /** Unique per entry; empty on entries written before ids existed. */
  id: string;
  /** The outcome is unknown: the server may hold the report, but no code reached us. */
  unconfirmed: boolean;
}

/** Whether OFMHub takes reports right now. Without it, the GitHub form is the only path. */
export function reportUploadAvailable(): Promise<boolean> {
  return invoke<boolean>("report_upload_available");
}

/** `consent` is the player's tick, passed through rather than assumed: the backend refuses without it. Rejects with an `UploadFailure`. */
export function uploadReportBundle(
  snapshotId: string,
  reportText: string,
  fields: ReportFields,
  includeSave: boolean,
  consent: boolean,
): Promise<UploadReceipt> {
  return invoke<UploadReceipt>("upload_report_bundle", {
    request: {
      snapshotId,
      reportText,
      fields,
      includeSave,
      consent,
      screenshotPaths: [],
      packagePaths: [],
    },
  });
}

export function listSubmittedReports(): Promise<SubmittedReport[]> {
  return invoke<SubmittedReport[]>("list_submitted_reports");
}

/** That the last session crashed, and when — no message or trace, which carry paths. */
export interface CrashNotice {
  occurred_at: string;
  app_version: string;
}

export function crashNotice(): Promise<CrashNotice | null> {
  return invoke<CrashNotice | null>("crash_notice");
}

export function dismissCrashNotice(): Promise<void> {
  return invoke<void>("dismiss_crash_notice");
}

/**
 * The dialog is gone: the backend removes the held build, which may contain the player's save, and
 * the preview the dialog showed, `snapshotId`, when it had one.
 */
export function discardPreparedReport(snapshotId: string | null): Promise<void> {
  return invoke<void>("discard_prepared_report", { snapshotId });
}
