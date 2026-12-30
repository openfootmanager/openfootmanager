import { Trash2 } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "../components/ui";
import { clearAllSaves } from "../services/sessionService";
import { useGameStore } from "../store/gameStore";
import type { KeptCareer } from "../store/generated/KeptCareer";
import { resolveBackendError, saveDisplayName } from "../utils/backendI18n";
import { SettingRow } from "./Settings.components";

type Step =
  | { kind: "idle" | "confirm" | "clearing" | "cleared" }
  | { kind: "kept"; career: KeptCareer }
  | { kind: "failed"; error: unknown };

export function ClearSavesSetting() {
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
    try {
      const career = await clearAllSaves();
      setStep(career === null ? { kind: "cleared" } : { kind: "kept", career });
    } catch (error) {
      setStep({ kind: "failed", error });
    }
  };

  const status =
    step.kind === "kept"
      ? t("channelSaveDelete.stillOpen", { name: saveDisplayName(step.career.name) })
      : step.kind === "cleared"
        ? t("settings.savesCleared")
        : "";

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
              className={`inline-flex items-center gap-2 rounded-lg px-4 py-2 font-heading text-body font-bold uppercase tracking-label hover:underline focus:outline-none focus-visible:ring-2 focus-visible:ring-focus focus-visible:ring-offset-2 focus-visible:ring-offset-page aria-disabled:opacity-50 ${confirming ? "bg-sunken text-fg" : "bg-danger-tint text-danger"}`}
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
      {step.kind === "failed" && (
        <p role="alert" className="mt-2 break-words text-body text-danger">
          {resolveBackendError(step.error) || t("be.error.saveDeleteFailed")}
        </p>
      )}
    </div>
  );
}
