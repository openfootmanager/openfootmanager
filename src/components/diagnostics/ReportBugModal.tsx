import { type RefObject, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { logError } from "../../lib/logger";
import {
  type DiagnosticsReport,
  collectDiagnostics,
  discardPreparedReport,
  reportUploadAvailable,
} from "../../services/reportService";
import { useGameStore } from "../../store/gameStore";
import { useSettingsStore } from "../../store/settingsStore";
import {
  EMPTY_DRAFT,
  type ReportDraft,
  composeReportText,
  describeCareer,
  describeResolution,
  missingRequiredFields,
} from "./ReportBugModal.helpers";
import { Dialog } from "../ui";
import { ReportDescribeStep } from "./ReportDescribeStep";
import { ReportDialogActions } from "./ReportDialogActions";
import { ReportDialogHeader } from "./ReportDialogHeader";
import { ReportDoneStep } from "./ReportDoneStep";
import { ReportPreviewStep } from "./ReportPreviewStep";
import { ReportSentStep } from "./ReportSentStep";
import type { UploadRecheck } from "./ReportServerUnavailable";
import { usePackedReportBytes } from "./usePackedReportBytes";
import { useReportSubmission } from "./useReportSubmission";

type Step = "describe" | "preview" | "done" | "sent";

interface ReportBugModalProps {
  onClose: () => void;
  /** What the form opens with: empty, or prefilled after a crash (#569). */
  initialDraft?: ReportDraft;
  /** Called when a report is accepted, even if the dialog was closed while it was being sent. */
  onUploaded?: () => void;
}

/**
 * Whether OFMHub takes reports, and what this machine is; both fail closed. With online features
 * off the hub is not asked at all (#583): that question is a network call like any other.
 * `server.available` is null until that question has an answer, and keeps its last answer while
 * `server.askAgain` asks again.
 *
 * The diagnostics are the preview the backend holds for the export and the upload to send, so
 * without them nothing can leave: a failure says so, and `retryDiagnostics` asks again.
 */
function useReportEnvironment(onlineFeatures: boolean) {
  const [uploadAvailable, setUploadAvailable] = useState<boolean | null>(null);
  const [uploadRecheck, setUploadRecheck] = useState<UploadRecheck>("none");
  const [uploadAttempt, setUploadAttempt] = useState(0);
  const recheckUpload = useCallback(() => {
    setUploadRecheck("checking");
    setUploadAttempt((previous) => previous + 1);
  }, []);
  const [diagnostics, setDiagnostics] = useState<DiagnosticsReport | null>(null);
  const [diagnosticsFailed, setDiagnosticsFailed] = useState(false);
  const [diagnosticsAttempt, setDiagnosticsAttempt] = useState(0);
  const retryDiagnostics = useCallback(() => setDiagnosticsAttempt((previous) => previous + 1), []);

  // `uploadAttempt` is in the dependencies only to ask again.
  useEffect(() => {
    if (!onlineFeatures) {
      setUploadAvailable(null);
      setUploadRecheck("none");
      return;
    }
    let cancelled = false;
    const answer = (available: boolean) => {
      if (cancelled) return;
      setUploadAvailable(available);
      setUploadRecheck((previous) => (previous === "checking" ? "answered" : previous));
    };
    void reportUploadAvailable()
      .then(answer)
      .catch((error: unknown) => {
        logError(`[report] could not tell whether uploads are available: ${String(error)}`);
        answer(false);
      });
    return () => {
      cancelled = true;
    };
  }, [onlineFeatures, uploadAttempt]);

  // `diagnosticsAttempt` is in the dependencies only to ask again on a retry.
  useEffect(() => {
    let cancelled = false;
    setDiagnosticsFailed(false);
    void collectDiagnostics()
      .then((report) => {
        if (!cancelled) setDiagnostics(report);
      })
      .catch((error: unknown) => {
        logError(`[report] could not collect diagnostics: ${String(error)}`);
        if (!cancelled) setDiagnosticsFailed(true);
      });
    return () => {
      cancelled = true;
    };
  }, [diagnosticsAttempt]);

  const server = { available: uploadAvailable, recheck: uploadRecheck, askAgain: recheckUpload };
  return { server, diagnostics, diagnosticsFailed, retryDiagnostics };
}

/**
 * Both buttons that lead to the consent box go away or turn off when pressed, so the focus would
 * fall out of the dialog: it goes to the heading, then to the consent box once the hub says it
 * takes reports. The dialog does not scroll up to the heading, so the player still sees what the
 * button they pressed did.
 */
function useConsentFocus(headingRef: RefObject<HTMLHeadingElement | null>) {
  const [consentTakesFocus, setConsentTakesFocus] = useState(false);
  const leadToConsent = (ask: () => void) => {
    setConsentTakesFocus(true);
    headingRef.current?.focus({ preventScroll: true });
    ask();
  };
  return {
    consentTakesFocus,
    leadToConsent,
    leaveFocusAlone: () => setConsentTakesFocus(false),
  };
}

/**
 * Report a bug without leaving the game.
 *
 * Describe, then preview: the player sees every file and field that is about to leave their machine,
 * with sizes, before anything is written or sent. The preview is also the consent screen. The
 * prefilled GitHub form needs no server, so it stays as the path for a player who declines and the
 * fallback whenever an upload fails.
 */

export function ReportBugModal({
  onClose,
  onUploaded,
  initialDraft = EMPTY_DRAFT,
}: ReportBugModalProps) {
  const { t } = useTranslation();
  const [step, setStep] = useState<Step>("describe");
  const [draft, setDraft] = useState<ReportDraft>(initialDraft);
  const [showErrors, setShowErrors] = useState(false);
  const [includeSave, setIncludeSave] = useState(false);
  const [consent, setConsent] = useState(false);
  const headingRef = useRef<HTMLHeadingElement>(null);
  const onlineFeatures = useSettingsStore((state) => state.settings.online_features);
  const updateSettings = useSettingsStore((state) => state.updateSettings);
  const { server, diagnostics, diagnosticsFailed, retryDiagnostics } =
    useReportEnvironment(onlineFeatures);
  const { consentTakesFocus, leadToConsent, leaveFocusAlone } = useConsentFocus(headingRef);

  // Where the player was when it broke. The backend deliberately does not duplicate this: the
  // career lives here, and a second copy across the IPC boundary can disagree.
  const gameState = useGameStore((state) => state.gameState);
  const careerLine = useMemo(() => describeCareer(gameState), [gameState]);
  const missing = useMemo(() => missingRequiredFields(draft), [draft]);
  const logBytes = useMemo(
    () =>
      diagnostics === null
        ? null
        : diagnostics.log_files.reduce((total, file) => total + file.bytes, 0),
    [diagnostics],
  );

  // Fails closed: offering to attach a save we cannot confirm exists is the same mistake as
  // denying one that does. The export reads the same `get_save_id()` behind this flag.
  const canAttachSave = diagnostics?.has_active_save === true;

  const reportText = () =>
    composeReportText(
      draft,
      {
        whatHappened: t("reportBug.whatHappened"),
        expected: t("reportBug.expected"),
        steps: t("reportBug.steps"),
        frequencyLabel: t("reportBug.frequencyLabel"),
        frequency: t(`reportBug.frequency.${draft.frequency}`),
        career: t("reportBug.gameContext"),
      },
      careerLine,
    );

  const packedReport = usePackedReportBytes(reportText(), step === "preview");
  const reportBytes = packedReport.bytes;
  const previewFailed = diagnosticsFailed || packedReport.failed;
  const previewReading = !previewFailed && (diagnostics === null || reportBytes === null);
  // The Retry button goes with the failure it answers, so the focus goes to the heading rather
  // than out of the dialog.
  const retryPreview = () => {
    headingRef.current?.focus();
    if (diagnosticsFailed) retryDiagnostics();
    if (packedReport.failed) packedReport.retry();
  };

  const submission = useReportSubmission(
    {
      draft,
      careerLine,
      reportText,
      includeSaveInBundle: canAttachSave && includeSave,
      consent,
      diagnostics,
      onUploaded,
    },
    { onSent: () => setStep("sent"), onExported: () => setStep("done") },
  );
  const { working } = submission;
  const busy = working !== null;
  const canUpload = onlineFeatures && server.available === true;
  // The one-tap opt-in the maintainer allowed (#583): the player turns online features on for good,
  // from the place where they find out they need them.
  const turnOnlineOn = () => leadToConsent(() => void updateSettings({ online_features: true }));
  // Consent is to the files and the sizes on screen, so it cannot be given before every one of
  // them has been read and shown: the list, and the size of what the player wrote (#1664).
  const canConsent = diagnostics !== null && reportBytes !== null && !busy;

  // Leaving during an export would let it finish and open the browser on a report the player had
  // just dismissed. An upload is safe to leave: the backend finishes it and records the code.
  const requestClose = useCallback(() => {
    if (working === "export") return;
    onClose();
  }, [working, onClose]);

  // The backend keeps the first build so a retry resends the same bytes; once the dialog is gone
  // that copy, which may hold the save, must go too, with the preview it was built from.
  const shownSnapshot = useRef<string | null>(null);
  shownSnapshot.current = diagnostics?.snapshot_id ?? null;
  useEffect(
    () => () => {
      void discardPreparedReport(shownSnapshot.current).catch((error: unknown) => {
        logError(`[report] could not discard the prepared report: ${String(error)}`);
      });
    },
    [],
  );

  // On every step, so the new title is announced and the next Tab starts inside the dialog.
  useEffect(() => {
    headingRef.current?.focus();
  }, [step]);

  // Agreeing to send one bundle is not agreeing to send another: anything that changes what would
  // be sent takes the tick away.
  const changeIncludeSave = (checked: boolean) => {
    setIncludeSave(checked);
    setConsent(false);
  };
  useEffect(() => {
    setConsent(false);
  }, [diagnostics]);

  const handleContinue = () => {
    setShowErrors(missing.length > 0);
    if (missing.length === 0) setStep("preview");
  };

  const handleBack = () => {
    setConsent(false);
    leaveFocusAlone();
    submission.clearFailure();
    setStep("describe");
  };

  return (
    // `busy` because the export refuses Escape and the close button: without it the refusal is
    // silent to a screen reader, and the dialog just appears to stop responding.
    <Dialog
      labelledBy="report-bug-title"
      onClose={requestClose}
      busy={busy}
      className="w-full max-w-lg max-h-[90vh] overflow-y-auto rounded-xl p-6"
    >
      <ReportDialogHeader
        step={step}
        canUpload={canUpload}
        closeDisabled={working === "export"}
        onClose={requestClose}
        headingRef={headingRef}
      />

      {step === "describe" && (
        <ReportDescribeStep
          draft={draft}
          onDraftChange={(change) => setDraft((prev) => ({ ...prev, ...change }))}
          showErrors={showErrors}
          missing={missing}
        />
      )}
      {step === "preview" && (
        <ReportPreviewStep
          diagnostics={diagnostics}
          careerLine={careerLine}
          reportBytes={reportBytes}
          resolution={describeResolution(window.screen)}
          logBytes={logBytes}
          canAttachSave={canAttachSave}
          includeSave={includeSave}
          onIncludeSaveChange={changeIncludeSave}
          busy={busy}
          canUpload={canUpload}
          onlineOff={!onlineFeatures}
          onTurnOnlineOn={turnOnlineOn}
          serverUnavailable={onlineFeatures && server.available === false}
          uploadRecheck={server.recheck}
          onRecheckUpload={() => leadToConsent(server.askAgain)}
          focusConsentOnArrival={consentTakesFocus}
          consent={consent}
          canConsent={canConsent}
          onConsentChange={setConsent}
          failure={submission.failure}
          failureKind={submission.failureKind}
          failureDetail={submission.failureDetail}
          previewFailed={previewFailed}
          previewReading={previewReading}
          onRetryPreview={retryPreview}
        />
      )}
      {step === "sent" && submission.receipt && <ReportSentStep receipt={submission.receipt} />}
      {step === "done" && submission.summary && (
        <ReportDoneStep summary={submission.summary} browserFailed={submission.browserFailed} />
      )}

      <ReportDialogActions
        step={step}
        canUpload={canUpload}
        busy={busy}
        canSend={consent && canConsent}
        canSave={diagnostics !== null}
        onContinue={handleContinue}
        onCancel={requestClose}
        onSend={() => void submission.upload()}
        onSaveInstead={() => void submission.exportAndOpenForm()}
        onBack={handleBack}
        onFinish={onClose}
      />
    </Dialog>
  );
}
