import type { RatedTone } from "../../store/types";

/**
 * The colour classes for a step on the backend's good-to-bad scale. The backend picks the step
 * (a condition band, a tier); these only say how each step is painted, so no screen compares a
 * number against a threshold of its own.
 */
export const TONE_TEXT: Record<RatedTone, string> = {
  top: "text-tone-top",
  good: "text-tone-good",
  fair: "text-tone-fair",
  low: "text-tone-low",
  bad: "text-tone-bad",
};

/** Chrome contrasts with every solid fill. The outline separates the track from dark panels. */
export const TONE_TRACK = "bg-chrome ring-1 ring-line-strong";

/** A bar or dot filled in a step of the scale. */
export const TONE_FILL: Record<RatedTone, string> = {
  top: "bg-tone-top-solid",
  good: "bg-tone-good-solid",
  fair: "bg-tone-fair-solid",
  low: "bg-tone-low-solid",
  bad: "bg-tone-bad-solid",
};

/** Text in the step a backend status carries; muted until the status is known. */
export function toneTextClass(status: { tone: RatedTone } | undefined): string {
  return status ? TONE_TEXT[status.tone] : "text-fg-muted";
}

/**
 * A fill for a bar on a dark (`bg-chrome`) track, which every step shows on in any theme (the steps
 * do not change with it); neutral until the step is known.
 */
export function toneFillClass(tone: RatedTone | undefined): string {
  return tone ? TONE_FILL[tone] : "bg-chrome-fg-muted";
}

/** A ring or outline in a step of the scale. */
export const TONE_RING: Record<RatedTone, string> = {
  top: "border-tone-top-solid",
  good: "border-tone-good-solid",
  fair: "border-tone-fair-solid",
  low: "border-tone-low-solid",
  bad: "border-tone-bad-solid",
};
