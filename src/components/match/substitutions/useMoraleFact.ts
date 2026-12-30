import { useTranslation } from "react-i18next";
import { useMoraleBands } from "../../../hooks/useMoraleBands";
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
    const text = status ? [number, t(status.label_key)].join(" · ") : number;
    return { text, score, className: toneTextClass(status) };
  };
}
