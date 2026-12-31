import { type Ref, useImperativeHandle, useState } from "react";
import { useTranslation } from "react-i18next";

import type { MissedDaysProgress } from "../store/generated/MissedDaysProgress";
import { ProgressBar } from "./ui";

/** Tells the bar how far the missed days have got; null takes it away. */
export type ShowMissedDays = (progress: MissedDaysProgress | null) => void;

interface MissedDaysBarProps {
  ref?: Ref<ShowMissedDays>;
  /** What is being played, translated: it names the bar, and is written above it. */
  label: string;
  className?: string;
}

/** The bar can appear out of sight: under the last save of a list that scrolls. */
function bringIntoView(bar: HTMLDivElement | null) {
  bar?.scrollIntoView?.({ block: "nearest" });
}

/**
 * How many of the days whose matches a career missed have been played, while it starts or loads.
 * Hundreds of days are reported in a few seconds, so the bar keeps the count itself: the page around
 * it is not drawn again for each.
 */
export default function MissedDaysBar({ ref, label, className = "" }: MissedDaysBarProps) {
  const { t } = useTranslation();
  // Null until the backend plays a day the career missed, which for most careers is never.
  const [progress, setProgress] = useState<MissedDaysProgress | null>(null);
  useImperativeHandle(ref, () => setProgress, []);
  if (!progress) return null;

  return (
    // The same function each time, so React calls it as the bar appears and not for each day.
    <div ref={bringIntoView} className={`flex flex-col gap-1.5 ${className}`}>
      <div className="flex justify-between gap-3 text-body">
        <span className="text-fg">{label}</span>
        <span className="shrink-0 tabular-nums text-fg-muted">
          {t("common.dayOfTotal", {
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
