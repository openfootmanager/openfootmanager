import { type RefObject, useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "../ui";
import type { Abandonment } from "./abandonment";

interface AbandonedMatchNoticeProps {
  abandonment: Abandonment;
  homeName: string;
  awayName: string;
  /** Leaves the match screen. Only there is the notice news, so only there is it read out. */
  onContinue?: () => void;
  /** The Continue button, for a screen that has to put the focus on it. */
  continueRef?: RefObject<HTMLButtonElement | null>;
}

/** Why a match ended before its time, and what that did to the result. */
export function AbandonedMatchNotice({
  abandonment,
  homeName,
  awayName,
  onContinue,
  continueRef,
}: AbandonedMatchNoticeProps) {
  const { t } = useTranslation();
  const [leaving, setLeaving] = useState(false);
  const { minute, shortSide } = abandonment;
  const reason =
    shortSide === "Both"
      ? t("match.abandoned.bothShort", { minute })
      : t("match.abandoned.oneShort", {
          minute,
          team: shortSide === "Home" ? homeName : awayName,
          opponent: shortSide === "Home" ? awayName : homeName,
        });

  return (
    <div
      role={onContinue ? "alert" : undefined}
      className="flex flex-wrap items-center justify-between gap-4 rounded-xl border border-line bg-panel px-4 py-3 text-left text-fg"
    >
      <div className="min-w-0 flex-1">
        <p className="text-lead font-heading font-bold text-danger">{t("match.abandoned.title")}</p>
        <p className="text-body">{reason}</p>
        <p className="text-body text-fg-muted">{t("match.abandoned.recordsCount")}</p>
      </div>
      {onContinue && (
        <Button
          ref={continueRef}
          type="button"
          disabled={leaving}
          onClick={() => {
            // A second finish of the same match is refused, so the button works once.
            setLeaving(true);
            onContinue();
          }}
        >
          {t("match.continue")}
        </Button>
      )}
    </div>
  );
}
