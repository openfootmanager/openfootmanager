import { Trash2 } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "../components/ui";
import { clearAllSaves } from "../services/sessionService";
import { useGameStore } from "../store/gameStore";
import type { ClearSavesReport } from "../store/generated/ClearSavesReport";
import { resolveBackendError, saveDisplayName } from "../utils/backendI18n";
import { SettingRow } from "./Settings.components";

type Step =
  | { kind: "idle" | "confirm" | "clearing" | "cleared" }
  | { kind: "report"; report: ClearSavesReport }
  | { kind: "failed"; error: unknown };

function hasWarnings(report: ClearSavesReport) {
  return report.failed_names.length > 0 || report.unread_count > 0 || report.index_update_failed;
}

function ClearWarnings({ report, kept }: { report: ClearSavesReport; kept: string }) {
  const { t, i18n } = useTranslation();
  const { failed_names, unread_count, index_update_failed } = report;

  const loadGame = t("menu.loadGame");
  const onlyIndexFailed = !kept && failed_names.length === 0 && unread_count === 0;

  // As in the contract sheet, use plain keys until #467. For whole files,
  // Czech and Russian need a separate form for "few".
  const form = new Intl.PluralRules(i18n.language).select(unread_count);
  const key = form === "one" || form === "few" ? form : "other";
  return (
    <div role="alert" className="mt-2 space-y-1 break-words text-body text-danger">
      {failed_names.length > 0 && (
        <p>
          {t("settings.clearFailedNames", { names: failed_names.map(saveDisplayName).join(", ") })}
        </p>
      )}
      {unread_count > 0 && (
        <p>
          {t(`settings.unreadFilesLeft.${key}`, {
            files: unread_count.toLocaleString(i18n.language),
            loadGame,
          })}
        </p>
      )}
      {index_update_failed && (
        <p>
          {onlyIndexFailed
            ? t("settings.clearedListOutdated", { loadGame })
            : t("settings.deletedStillListed", { loadGame })}
        </p>
      )}
      {kept && <p className="text-fg">{kept}</p>}
    </div>
  );
}

export function ClearSavesSetting({
  onClearingChange,
}: {
  onClearingChange?: (busy: boolean) => void;
}) {
  const { t } = useTranslation();
  const inCareer = useGameStore((state) => state.hasActiveGame);
  const [step, setStep] = useState<Step>({ kind: "idle" });
  const trigger = useRef<HTMLButtonElement>(null);
  const confirming = step.kind === "confirm";
  const busy = step.kind === "clearing";

  useEffect(() => {
    if (step.kind !== "cleared") return;
    const timer = setTimeout(() => setStep({ kind: "idle" }), 3000);
    return () => clearTimeout(timer);
  }, [step.kind]);

  const confirm = async () => {
    trigger.current?.focus();
    setStep({ kind: "clearing" });
    onClearingChange?.(true);
    try {
      const report = await clearAllSaves();
      const clean = !report.kept && !hasWarnings(report);
      setStep(clean ? { kind: "cleared" } : { kind: "report", report });
    } catch (error) {
      setStep({ kind: "failed", error });
    } finally {
      onClearingChange?.(false);
    }
  };

  const kept =
    step.kind === "report" && step.report.kept
      ? t("channelSaveDelete.stillOpen", { name: saveDisplayName(step.report.kept.name) })
      : "";
  // Keep mixed results in one announcement so the alert cannot interrupt
  // the reason the open career stayed.
  const warnings = step.kind === "report" && hasWarnings(step.report) ? step.report : null;
  const status = step.kind === "cleared" ? t("settings.savesCleared") : warnings ? "" : kept;

  return (
    <div className="mt-2 border-t border-line pt-4">
      <SettingRow
        label={t("settings.clearSaves")}
        description={
          inCareer ? t("settings.clearSavesDuringCareerDesc") : t("settings.clearSavesDesc")
        }
        danger
      >
        {(_, descriptionId) => (
          // Keep Cancel under the pointer on a double click, with Confirm next in the tab order.
          <div className="flex flex-row-reverse flex-wrap items-center gap-2">
            <button
              ref={trigger}
              type="button"
              aria-describedby={descriptionId}
              aria-disabled={busy}
              onClick={() => {
                if (!busy) setStep({ kind: confirming ? "idle" : "confirm" });
              }}
              className={`inline-flex items-center gap-2 rounded-lg px-4 py-2 font-heading text-body font-bold uppercase tracking-label hover:underline focus:outline-hidden focus-visible:ring-2 focus-visible:ring-focus focus-visible:ring-offset-2 focus-visible:ring-offset-page aria-disabled:opacity-50 ${confirming ? "bg-sunken text-fg" : "bg-danger-tint text-danger"}`}
            >
              {!confirming && <Trash2 aria-hidden="true" className="h-4 w-4" />}
              {confirming ? t("common.cancel") : t("settings.clear")}
            </button>
            {confirming && (
              <Button
                type="button"
                variant="ghost"
                aria-describedby={descriptionId}
                onClick={confirm}
              >
                <span className="text-danger">{t("common.confirm")}</span>
              </Button>
            )}
          </div>
        )}
      </SettingRow>
      <p role="status" className={status ? "mt-2 break-words text-body text-positive" : "sr-only"}>
        {status}
      </p>
      {warnings && <ClearWarnings report={warnings} kept={kept} />}
      {step.kind === "failed" && (
        <p role="alert" className="mt-2 break-words text-body text-danger">
          {resolveBackendError(step.error) || t("be.error.saveDeleteFailed")}
        </p>
      )}
    </div>
  );
}
