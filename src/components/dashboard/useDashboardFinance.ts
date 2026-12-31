import { useEffect, useState } from "react";

import { getFinanceSnapshot, type TeamFinanceSnapshotData } from "../../services/financeService";
import type { GameStateData } from "../../store/gameStore";

export function useDashboardFinance(gameState: GameStateData | null) {
  const [financeVerdict, setFinanceVerdict] = useState<{
    teamId: string;
    snapshot: TeamFinanceSnapshotData;
  } | null>(null);

  useEffect(() => {
    const teamId = gameState?.manager.team_id;
    if (!gameState || !teamId) {
      setFinanceVerdict(null);
      return;
    }

    let cancelled = false;
    void getFinanceSnapshot(teamId)
      .then(({ snapshot }) => {
        if (!cancelled) {
          setFinanceVerdict({ teamId, snapshot });
        }
      })
      .catch((error) => {
        console.error("Failed to load dashboard finance snapshot:", error);
        if (!cancelled) {
          setFinanceVerdict(null);
        }
      });

    return () => {
      cancelled = true;
    };
  }, [gameState]);

  if (!gameState) return null;
  return financeVerdict?.teamId === gameState.manager.team_id ? financeVerdict.snapshot : null;
}
