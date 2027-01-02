import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { AlertTriangle } from "lucide-react";

import { formatDate } from "../../lib/dateFormatting";
import { logError } from "../../lib/logger";
import { crashNotice, dismissCrashNotice } from "../../services/reportService";
import type { CrashNotice } from "../../store/generated/CrashNotice";
import { Button, Dialog } from "../ui";
import { EMPTY_DRAFT, type ReportDraft } from "./ReportBugModal.helpers";

interface CrashReportPromptProps {
  /** Open the report, its "what happened" filled with when, which version and what the game said. */
  onReport: (draft: ReportDraft) => void;
  /** Called once the prompt has nothing more to ask, so the main menu can ask its next question. */
  onSettled?: () => void;
  /** Another dialog is open: keep a pending notice and show it once that dialog closes. */
  suspended?: boolean;
}

/** A crash record from an older build may lack any of what the prefill's sentence names. */
const orDash = (value: string) => (value === "" ? "—" : value);

/**
 * The crash record only survives until this session ends, so the main menu asks once. Either answer
 * is final for this launch: the backend clears the crash file at startup.
 */
export function CrashReportPrompt({
  onReport,
  onSettled,
  suspended = false,
}: CrashReportPromptProps) {
  const { t, i18n } = useTranslation();
  const [notice, setNotice] = useState<CrashNotice | null>(null);

  useEffect(() => {
    let cancelled = false;
    void crashNotice()
      .then((pending) => {
        if (cancelled) return;
        setNotice(pending ?? null);
        if (!pending) onSettled?.();
      })
      .catch((error: unknown) => {
        // A prompt is a courtesy. Failing to offer it must not get in front of the menu.
        logError(`[report] could not read the crash notice: ${String(error)}`);
        if (!cancelled) onSettled?.();
      });
    return () => {
      cancelled = true;
    };
  }, [onSettled]);

  const answer = useCallback(
    (report: boolean) => {
      setNotice(null);
      void dismissCrashNotice().catch((error: unknown) => {
        logError(`[report] could not record the crash prompt answer: ${String(error)}`);
      });
      if (report && notice !== null) {
        // The message arrives already redacted; the form redacts what it sends again, as it does
        // for anything the player types, and the player can edit it before then.
        const whatHappened = t("crashPrompt.prefill", {
          date: orDash(formatDate(notice.occurred_at, i18n.language)),
          version: orDash(notice.app_version),
          message: orDash(notice.message),
        });
        onReport({ ...EMPTY_DRAFT, whatHappened });
      }
      onSettled?.();
    },
    [notice, onReport, onSettled, t, i18n.language],
  );

  if (notice === null || suspended) return null;
  return <CrashPromptDialog notice={notice} onAnswer={answer} />;
}

/** Split out so its focus handling starts when the dialog appears, not when the menu mounts. */
function CrashPromptDialog({
  notice,
  onAnswer,
}: {
  notice: CrashNotice;
  onAnswer: (report: boolean) => void;
}) {
  const { t, i18n } = useTranslation();
  const headingRef = useRef<HTMLHeadingElement>(null);
  const decline = useCallback(() => onAnswer(false), [onAnswer]);

  useEffect(() => {
    headingRef.current?.focus();
  }, []);

  return (
    <Dialog
      labelledBy="crash-prompt-title"
      describedBy="crash-prompt-body"
      onClose={decline}
      className="w-full max-w-md rounded-xl p-6"
    >
      <div className="flex items-start gap-3">
        <span className="text-accent-600 dark:text-accent-400 shrink-0 mt-0.5">
          <AlertTriangle className="w-5 h-5" aria-hidden="true" />
        </span>
        <div className="flex-1 min-w-0">
          <h2
            id="crash-prompt-title"
            ref={headingRef}
            tabIndex={-1}
            className="font-heading font-bold uppercase tracking-wider text-xl text-gray-900 dark:text-gray-100 focus:outline-hidden"
          >
            {t("crashPrompt.title")}
          </h2>
          <p id="crash-prompt-body" className="mt-2 text-sm text-gray-700 dark:text-gray-300">
            {t("crashPrompt.body")}
          </p>
          <p className="mt-2 text-xs font-mono text-gray-600 dark:text-gray-400">
            <time dateTime={notice.occurred_at}>
              {orDash(formatDate(notice.occurred_at, i18n.language))}
            </time>
            {notice.app_version !== "" && ` · v${notice.app_version}`}
          </p>
        </div>
      </div>
      <div className="flex gap-3 mt-6">
        <Button className="flex-1" onClick={() => onAnswer(true)}>
          {t("crashPrompt.report")}
        </Button>
        <Button variant="outline" onClick={decline}>
          {t("crashPrompt.notNow")}
        </Button>
      </div>
    </Dialog>
  );
}
