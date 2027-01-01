import { useCallback } from "react";

import { getConditionBands } from "../services/squadService";
import type { ConditionStatus } from "../store/types";
import { createBackendTable } from "./createBackendTable";

const conditionBands = createBackendTable(() => getConditionBands(), "condition bands");

/** Forget the loaded table, so a test can start from the first request again. */
export const resetConditionBandsCache = conditionBands.reset;

/**
 * The band of a condition, as the backend defines it: for a number that changes under the screen
 * (a live match) or that no player projection carries. Undefined until the table arrives, and a
 * screen then paints the number as neutral.
 */
export function useConditionBands(): (condition: number) => ConditionStatus | undefined {
  const bands = conditionBands.useTable();
  return useCallback((condition) => bands[Math.round(condition)], [bands]);
}
