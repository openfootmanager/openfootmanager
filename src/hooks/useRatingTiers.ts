import { useCallback } from "react";

import { getRatingTiers, type RatingTier } from "../services/squadService";
import { createBackendTable } from "./createBackendTable";

const ratingTiers = createBackendTable(() => getRatingTiers(), "rating tiers");

/** Forget the loaded table, so a test can start from the first request again. */
export const resetRatingTiersCache = ratingTiers.reset;

/**
 * The tier a rating (an ovr or a potential) is in, as the backend defines it. The table is the
 * backend's answer for every rating, so no screen holds a cut-off; ratings read as "Rest" until it
 * arrives. It needs no game, so the package editor uses it too.
 */
export function useRatingTiers(): (rating: number) => RatingTier {
  const tiers = ratingTiers.useTable();
  return useCallback((rating) => tiers[Math.round(rating)] ?? "Rest", [tiers]);
}
