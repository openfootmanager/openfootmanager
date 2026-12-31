import type { useTranslation } from "react-i18next";

import { formatOrdinal } from "../../lib/ordinal";
import type { BoardExpectationView } from "../../store/generated/BoardExpectationView";

export type Translate = ReturnType<typeof useTranslation>["t"];

export interface NumberWords {
  points: (value: number) => string;
  signed: (value: number) => string;
  place: (value: number) => string;
}

export function numberWords(language: string, t: Translate): NumberWords {
  const points = new Intl.NumberFormat(language, { maximumFractionDigits: 1 });
  const signed = new Intl.NumberFormat(language, {
    maximumFractionDigits: 1,
    signDisplay: "exceptZero",
  });
  return {
    points: (value) => points.format(value),
    signed: (value) => signed.format(value),
    place: (value) => formatOrdinal(value, language, t, "place"),
  };
}

/** A whole edition's target: the place or the points, met by either, or the points alone. */
export function editionTargetText(
  { position_target, points_floor }: BoardExpectationView,
  words: NumberWords,
  t: Translate,
): string {
  return position_target === null
    ? t("home.board.targetPoints", { points: points_floor })
    : t("home.board.targetPlace", { place: words.place(position_target), points: points_floor });
}
