import { useEffect, useState } from "react";
import { getFinanceSnapshot } from "../services/financeService";

/** Only expose the club's own transfer room for the current career state. */
export function useTransferBudget(teamId: string | null, revision: object) {
  const [budget, setBudget] = useState<{
    teamId: string;
    revision: object;
    available: number;
    committed: number;
    weeklyPlayerWages: number | null;
  } | null>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    if (teamId === null) return;
    let cancelled = false;
    setFailed(false);
    void getFinanceSnapshot(teamId)
      .then(({ snapshot }) => {
        if (!cancelled)
          setBudget({
            teamId,
            revision,
            available: snapshot.availableTransferBudget,
            committed: snapshot.committedTransferFees,
            weeklyPlayerWages: snapshot.weeklyPlayerWages ?? null,
          });
      })
      .catch(() => {
        if (!cancelled) setFailed(true);
      });
    return () => {
      cancelled = true;
    };
  }, [teamId, revision]);

  const current = budget?.teamId === teamId && budget.revision === revision ? budget : null;
  return { current, failed };
}
