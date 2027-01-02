import { AlertTriangle, FileText, Package } from "lucide-react";
import { type ChangeEvent, useEffect, useId, useRef } from "react";
import { useTranslation } from "react-i18next";

import type {
  DiagnosticsReport,
  UnreadableCell,
  UploadFailureKind,
} from "../../services/reportService";
import { Button } from "../ui";
import { CheckboxRow } from "./CheckboxRow";
import { PreviewRow } from "./PreviewRow";
import { describeBuild, describeMachine, formatBytes } from "./ReportBugModal.helpers";
import { ReportServerUnavailable, type UploadRecheck } from "./ReportServerUnavailable";

interface ReportPreviewStepProps {
  diagnostics: DiagnosticsReport | null;
  careerLine: string;
  /** `report.md` as the bundle packs it: the player's text, redacted, in UTF-8 bytes. */
  reportBytes: number | null;
  /** The screen size the GitHub form is told about; empty when the window cannot say. */
  resolution: string;
  logBytes: number | null;
  canAttachSave: boolean;
  includeSave: boolean;
  onIncludeSaveChange: (checked: boolean) => void;
  busy: boolean;
  canUpload: boolean;
  /** Online features are off: the report can be saved or opened on GitHub, not sent from here. */
  onlineOff?: boolean;
  onTurnOnlineOn?: () => void;
  /** The report server answered that it can't take the report, or could not be reached. */
  serverUnavailable?: boolean;
  uploadRecheck?: UploadRecheck;
  onRecheckUpload?: () => void;
  /** The player just asked to send from here: the consent box takes the focus when it appears. */
  focusConsentOnArrival?: boolean;
  consent: boolean;
  canConsent: boolean;
  onConsentChange: (checked: boolean) => void;
  failure: string | null;
  failureKind: UploadFailureKind | null;
  failureDetail: string | null;
  /** Part of the preview could not be read: nothing can be consented to until a retry reads it. */
  previewFailed?: boolean;
  /** Part of the preview is still being read, so consent and saving wait. */
  previewReading?: boolean;
  onRetryPreview?: () => void;
}

/**
 * Every unreadable save record the report names, by location: table, row and column, the row
 * already through the redactor. Listed in full because `diagnostics.json` carries every one, and
 * the preview is the consent screen (#1664). Scrolls when long, so it takes the focus to be
 * scrolled from the keyboard.
 */
function UnreadableRecords({ records }: { records: UnreadableCell[] }) {
  const { t } = useTranslation();
  const labelId = useId();
  if (records.length === 0) return null;
  return (
    <div className="mt-1.5 flex flex-col text-caption">
      <p id={labelId} className="text-fg-subtle">
        {t("reportBug.detailUnreadableRecords")}
      </p>
      <ul
        aria-labelledby={labelId}
        // biome-ignore lint/a11y/noNoninteractiveTabindex: a scrolling list must be reachable by keyboard to scroll
        tabIndex={0}
        className="mt-0.5 flex max-h-24 flex-col gap-0.5 overflow-y-auto rounded font-mono text-fg-muted break-all focus:outline-hidden focus-visible:ring-2 focus-visible:ring-focus focus-visible:ring-offset-2 focus-visible:ring-offset-panel"
      >
        {records.map((record, index) => (
          <li key={`${index}-${record.table}-${record.row_id}-${record.column}`}>
            {record.table} · {record.row_id} · {record.column}
          </li>
        ))}
      </ul>
    </div>
  );
}

export function ReportPreviewStep({
  diagnostics,
  careerLine,
  reportBytes,
  resolution,
  logBytes,
  canAttachSave,
  includeSave,
  onIncludeSaveChange,
  busy,
  canUpload,
  onlineOff = false,
  onTurnOnlineOn,
  serverUnavailable = false,
  uploadRecheck = "none",
  onRecheckUpload = () => {},
  focusConsentOnArrival = false,
  consent,
  canConsent,
  onConsentChange,
  failure,
  failureKind,
  failureDetail,
  previewFailed = false,
  previewReading = false,
  onRetryPreview,
}: ReportPreviewStepProps) {
  const { t, i18n } = useTranslation();
  const consentRow = useRef<HTMLDivElement>(null);
  // Once, when the box first becomes usable: it may still be waiting on the preview when the hub
  // answers, and a disabled box takes no focus.
  const focusedConsent = useRef(false);
  useEffect(() => {
    if (!focusConsentOnArrival) {
      focusedConsent.current = false;
      return;
    }
    if (canUpload && canConsent && !focusedConsent.current) {
      focusedConsent.current = true;
      consentRow.current?.querySelector("input")?.focus();
    }
  }, [canUpload, canConsent, focusConsentOnArrival]);
  const sized = (bytes: number | null | undefined) =>
    bytes === null || bytes === undefined ? undefined : formatBytes(bytes, i18n.language);
  const setupFacts =
    resolution === "" ? [] : [{ label: t("reportBug.detailScreen"), value: resolution }];
  const logFacts =
    diagnostics !== null && diagnostics.log_directory !== ""
      ? [{ label: t("reportBug.detailLogFolder"), value: diagnostics.log_directory }]
      : [];
  const saveSize =
    canAttachSave && diagnostics !== null && diagnostics.save_bytes !== null ? (
      <span className="text-[11px] font-mono text-gray-600 dark:text-gray-400 shrink-0">
        {formatBytes(diagnostics.save_bytes, i18n.language)}
      </span>
    ) : undefined;

  return (
    <div className="flex flex-col gap-2">
      {previewReading && (
        <p role="status" className="text-caption text-fg-muted">
          {t("reportBug.previewReading")}
        </p>
      )}
      {previewFailed && (
        <div
          role="alert"
          className="flex items-center justify-between gap-3 text-caption text-danger"
        >
          <p>{t("reportBug.previewFailed")}</p>
          <Button variant="outline" onClick={onRetryPreview} disabled={busy}>
            {t("common.retry")}
          </Button>
        </div>
      )}
      <PreviewRow
        icon={<FileText className="w-4 h-4" />}
        name={t("reportBug.itemWhatYouWrote")}
        detail={t("reportBug.itemWhatYouWroteDesc")}
        size={sized(reportBytes)}
      />
      <PreviewRow
        icon={<Package className="w-4 h-4" />}
        name={t("reportBug.itemSetup")}
        detail={[describeBuild(diagnostics), describeMachine(diagnostics), careerLine]
          .filter((part) => part !== "")
          .join(" · ")}
        size={sized(diagnostics?.diagnostics_bytes)}
        facts={setupFacts}
      >
        <UnreadableRecords records={diagnostics?.unreadable_records ?? []} />
      </PreviewRow>
      <PreviewRow
        icon={<FileText className="w-4 h-4" />}
        name={t("reportBug.itemLogs")}
        detail={t("reportBug.itemLogsDesc")}
        size={sized(logBytes)}
        files={diagnostics?.log_files}
        facts={logFacts}
      />
      {diagnostics?.crash_on_previous_run && (
        <PreviewRow
          icon={<AlertTriangle className="w-4 h-4" />}
          name={t("reportBug.itemCrash")}
          detail={t("reportBug.itemCrashDesc")}
          size={sized(diagnostics.crash_record_bytes)}
        />
      )}

      <div className="h-px bg-gray-200 dark:bg-navy-600 my-1.5" />
      <p className="text-[11px] font-heading font-bold uppercase tracking-wider text-gray-500 dark:text-gray-400">
        {t("reportBug.optionalHeading")}
      </p>
      <CheckboxRow
        id="report-include-save"
        checked={canAttachSave && includeSave}
        disabled={!canAttachSave || busy}
        label={t("reportBug.includeSave")}
        description={
          canAttachSave ? t("reportBug.includeSaveDesc") : t("reportBug.includeSaveNoCareer")
        }
        onChange={(event: ChangeEvent<HTMLInputElement>) =>
          onIncludeSaveChange(event.target.checked)
        }
        trailing={saveSize}
      />

      {onlineOff && (
        <div className="flex flex-col gap-2 rounded-lg border border-line bg-sunken p-3">
          <p className="text-caption text-fg-muted">{t("reportBug.onlineOff")}</p>
          <Button variant="outline" onClick={onTurnOnlineOn} disabled={busy}>
            {t("reportBug.turnOnline")}
          </Button>
        </div>
      )}

      {serverUnavailable && (
        <ReportServerUnavailable recheck={uploadRecheck} busy={busy} onTryAgain={onRecheckUpload} />
      )}

      {canUpload && (
        <div ref={consentRow} className="flex flex-col gap-2">
          <div className="h-px bg-gray-200 dark:bg-navy-600 my-1.5" />
          <CheckboxRow
            id="report-consent"
            checked={consent}
            disabled={!canConsent}
            label={t("reportBug.consentLabel")}
            description={t("reportBug.consentDesc")}
            onChange={(event: ChangeEvent<HTMLInputElement>) =>
              onConsentChange(event.target.checked)
            }
          />
        </div>
      )}

      <p className="text-[11px] text-gray-600 dark:text-gray-400 mt-2">
        {canUpload ? t("reportBug.nothingSentYetUpload") : t("reportBug.nothingSentYet")}
      </p>
      {failure && (
        <div role="alert" className="flex flex-col gap-1 text-xs text-red-600 dark:text-red-400">
          <p>{failure}</p>
          {failureKind === "tooLarge" && canAttachSave && includeSave && (
            <p>{t("reportBug.tooLargeUntickSave")}</p>
          )}
          {failureKind !== null && <p>{t("reportBug.uploadFailedFallback")}</p>}
          {failureDetail !== null && (
            <details className="text-[11px] text-gray-600 dark:text-gray-400">
              <summary className="cursor-pointer rounded focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-primary-600 focus-visible:ring-offset-2 dark:focus-visible:ring-primary-400 dark:focus-visible:ring-offset-navy-800">
                {t("reportBug.technicalDetails")}
              </summary>
              <p className="mt-1 font-mono break-words select-text">{failureDetail}</p>
            </details>
          )}
        </div>
      )}
    </div>
  );
}
