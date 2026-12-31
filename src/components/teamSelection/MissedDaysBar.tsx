import { useTranslation } from "react-i18next";

import type { MissedDaysProgress } from "../../store/generated/MissedDaysProgress";
import { ProgressBar } from "../ui";

/** How many of the days the career opened too late for have been played, while it starts. */
export default function MissedDaysBar({ progress }: { progress: MissedDaysProgress }) {
  const { t } = useTranslation();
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
