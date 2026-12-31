import { type Ref, useImperativeHandle, useState } from "react";
import { useTranslation } from "react-i18next";

import type { MissedDaysProgress } from "../../store/generated/MissedDaysProgress";
import { ProgressBar } from "../ui";

/** Tells the bar how far the missed days have got; null takes it away. */
export type ShowMissedDays = (progress: MissedDaysProgress | null) => void;

/**
 * How many of the days the career opened too late for have been played, while it starts. Hundreds of
 * days are reported in a few seconds, so the bar keeps the count itself: the page and its table of
 * clubs are not drawn again for each.
 */
export default function MissedDaysBar({ ref }: { ref: Ref<ShowMissedDays> }) {
  const { t } = useTranslation();
  // Null until the backend plays a day the career missed, which for many careers is never.
  const [progress, setProgress] = useState<MissedDaysProgress | null>(null);
  useImperativeHandle(ref, () => setProgress, []);
  if (!progress) return null;

  const label = t("teamSelect.missedMatches.label");

  return (
    <div className="flex shrink-0 flex-col gap-1.5 border-b border-line bg-panel px-5 py-3">
      <div className="flex justify-between gap-3 text-body">
        <span className="text-fg">{label}</span>
        <span className="tabular-nums text-fg-muted">
          {t("teamSelect.missedMatches.days", {
            played: progress.days_played,
            total: progress.days,
          })}
        </span>
      </div>
      <ProgressBar
        value={Math.round((progress.days_played / progress.days) * 100)}
        variant="primary"
        size="md"
        label={label}
      />
    </div>
  );
}
