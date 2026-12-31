import { useTranslation } from "react-i18next";
import { useMoraleBands } from "../../hooks/useMoraleBands";
import { resolveBackendText } from "../../utils/backendI18n";
import { ProgressBar } from "./ProgressBar";
import { toneTextClass } from "./ratedTone";

type Morale = number | null | undefined;

/** For showWord, mark the available row or panel with @container/morale. Compact rows keep the tooltip and name. */
export function MoraleValue({
  value,
  suffix = "",
  showWord = false,
  hasVisibleLabel = false,
}: {
  value: Morale;
  suffix?: string;
  showWord?: boolean;
  /** An adjacent label already tells screen readers what the value measures. */
  hasVisibleLabel?: boolean;
}) {
  const { t } = useTranslation();
  const bands = useMoraleBands();
  if (value == null) return <span className="text-fg-muted">–</span>;
  const score = Math.round(value);
  const status = bands[score];
  const word = status && resolveBackendText(status.label_key, "");
  const number = `${score}${suffix}`;
  const name = [!hasVisibleLabel && t("common.morale"), number, word].filter(Boolean).join(" · ");
  return (
    <span
      role="img"
      aria-label={name}
      title={name}
      className={`inline-flex items-baseline gap-1 tabular-nums font-semibold ${toneTextClass(status)}`}
    >
      <span>{number}</span>
      {showWord && word && <span className="hidden @[12rem]/morale:inline">{word}</span>}
    </span>
  );
}

/** Decorative companion to MoraleValue. Never use the progress bar's automatic scale. */
export function MoraleBar({ value, size = "sm" }: { value: Morale; size?: "sm" | "md" }) {
  const bands = useMoraleBands();
  if (value == null) return null;
  const score = Math.round(value);
  return <ProgressBar value={score} tone={bands[score]?.tone} variant="muted" size={size} />;
}
