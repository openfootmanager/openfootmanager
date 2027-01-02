import { useId } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "../ui";

/** What came of the player's last "try again": nothing asked yet, still asking, or answered. */
export type UploadRecheck = "none" | "checking" | "answered";

interface ReportServerUnavailableProps {
  recheck: UploadRecheck;
  busy: boolean;
  onTryAgain: () => void;
}

/**
 * Why there is no Send: the report server did not say it takes reports. Shown only for a "no", so
 * once the player has asked again, "answered" here means it is still a "no".
 */
export function ReportServerUnavailable({
  recheck,
  busy,
  onTryAgain,
}: ReportServerUnavailableProps) {
  const { t } = useTranslation();
  const reasonId = useId();
  const checking = recheck === "checking";
  return (
    <div className="flex flex-col gap-2 rounded-lg border border-line bg-sunken p-3">
      <p id={reasonId} className="text-caption text-fg-muted">
        {t("reportBug.serverUnavailable")}
      </p>
      <div className="flex items-center gap-3">
        {/* Described by the reason: a preview that failed to load has a Retry button of its own. */}
        <Button
          variant="outline"
          className="shrink-0"
          aria-describedby={reasonId}
          onClick={onTryAgain}
          disabled={busy || checking}
        >
          {t("common.retry")}
        </Button>
        {/* Mounted empty with the box: a live region is only heard when its text changes. */}
        <p role="status" className="min-w-0 text-caption text-fg">
          {checking && t("reportBug.serverChecking")}
          {recheck === "answered" && t("reportBug.serverStillUnavailable")}
        </p>
      </div>
    </div>
  );
}
