import { AlertTriangle, FileText, Package } from "lucide-react";
import { type ChangeEvent, useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";

import type { DiagnosticsReport, UploadFailureKind } from "../../services/reportService";
import { Button } from "../ui";
import { CheckboxRow } from "./CheckboxRow";
import { PreviewRow } from "./PreviewRow";
import { describeBuild, describeMachine, formatBytes } from "./ReportBugModal.helpers";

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
  /** The player just turned online features on here: the consent box takes the focus when it appears. */
  focusConsentOnArrival?: boolean;
  consent: boolean;
  canConsent: boolean;
  onConsentChange: (checked: boolean) => void;
  failure: string | null;
  failureKind: UploadFailureKind | null;
  failureDetail: string | null;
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
  focusConsentOnArrival = false,
  consent,
  canConsent,
  onConsentChange,
  failure,
  failureKind,
  failureDetail,
}: ReportPreviewStepProps) {
  const { t, i18n } = useTranslation();
  const consentRow = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (canUpload && focusConsentOnArrival) consentRow.current?.querySelector("input")?.focus();
  }, [canUpload, focusConsentOnArrival]);
  const sized = (bytes: number | null | undefined) =>
    bytes === null || bytes === undefined ? undefined : formatBytes(bytes, i18n.language);
  const setupFacts = [
    ...(resolution === "" ? [] : [{ label: t("reportBug.detailScreen"), value: resolution }]),
    ...(diagnostics !== null && diagnostics.unreadable_records.length > 0
      ? [
          {
            label: t("reportBug.detailUnreadableRecords"),
            value: String(diagnostics.unreadable_records.length),
          },
        ]
      : []),
  ];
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
      />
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
              <summary className="cursor-pointer rounded focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary-600 focus-visible:ring-offset-2 dark:focus-visible:ring-primary-400 dark:focus-visible:ring-offset-navy-800">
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
