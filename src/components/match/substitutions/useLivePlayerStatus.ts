// The condition band of each of the user's players in the live match, as the backend rules it.
import { useCallback, useEffect, useState } from "react";

import { getLivePlayerStatus } from "../../../services/liveMatchService";
import type { LiveClubStatus } from "../../../store/generated/LiveClubStatus";
import type { ConditionStatus } from "../../../store/types";

/**
 * `conditionOf(playerId)`: the backend's band, word and tone for that player's condition now, or
 * undefined for one it does not know (and before the first answer). The figures are read again
 * whenever `revision` changes: pass something that changes with the match (its minute and the
 * substitutions made), so a band never outlives the number beside it.
 */
export function useLivePlayerStatus(revision: string): (playerId: string) => ConditionStatus | undefined {
  const [status, setStatus] = useState<LiveClubStatus | null>(null);

  // `revision` is the trigger: the effect does not read it, it only has to run when it changes.
  // biome-ignore lint/correctness/useExhaustiveDependencies: revision re-reads the figures
  useEffect(() => {
    let current = true;
    getLivePlayerStatus()
      .then((answer) => {
        if (current) setStatus(answer);
      })
      .catch((error: unknown) => {
        console.error("Live player status failed:", error);
        if (current) setStatus(null);
      });
    return () => {
      current = false;
    };
  }, [revision]);

  return useCallback(
    (playerId: string) => status?.players[playerId]?.condition,
    [status],
  );
}
