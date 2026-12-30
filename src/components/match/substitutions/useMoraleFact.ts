import { useTranslation } from "react-i18next";
import { useMoraleBands } from "../../../hooks/useMoraleBands";
import { resolveBackendText } from "../../../utils/backendI18n";
import { toneTextClass } from "../../ui/ratedTone";

/** The phrase read in a row's accessible name and shown beside the other swap facts. */
export function useMoraleFact() {
  const { t } = useTranslation();
  const bands = useMoraleBands();
  return (value: number | undefined) => {
    if (value == null) return undefined;
    const score = Math.round(value);
    const status = bands[score];
    const number = t("substitutions.moraleValue", { value: score });
    const word = status && resolveBackendText(status.label_key, "");
    const text = word ? [number, word].join(" · ") : number;
    return { text, className: toneTextClass(status) };
  };
}
