import { useCallback } from "react";

import { useClubAnswer } from "../../hooks/useClubAnswer";
import { getFinanceSnapshot } from "../../services/financeService";
import type { GameStateData } from "../../store/gameStore";

export function useDashboardFinance(gameState: GameStateData | null) {
  const teamId = gameState?.manager.team_id ?? undefined;
  const ask = useCallback(async () => (await getFinanceSnapshot(teamId)).snapshot, [teamId]);
  return useClubAnswer(teamId ? gameState : null, ask, "dashboard finances").value;
}
