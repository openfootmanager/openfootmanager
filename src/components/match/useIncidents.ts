import { useCallback, useState } from "react";

import { pendingIncident, unansweredAfterAChange } from "./incidents";
import { sendMatchCommand } from "./matchCommands";
import { rereadMatch } from "./rereadMatch";
import type { MatchIncident, MatchSnapshot } from "./types";

interface UseIncidentsArgs {
  snapshot: MatchSnapshot;
  /** The side the user manages; null for a spectator, who is asked nothing. */
  side: "Home" | "Away" | null;
  onSnapshotUpdate: (snapshot: MatchSnapshot) => void;
  /** The backend holds no live match any more: the way out of a prompt that can't be answered. */
  onMatchGone: () => void;
}

/**
 * The players the manager's side has lost and has not answered for, and the ways to answer: a
 * change the engine took, somebody in goal, or playing on.
 */
export function useIncidents({ snapshot, side, onSnapshotUpdate, onMatchGone }: UseIncidentsArgs) {
  const [unanswered, setUnanswered] = useState<readonly MatchIncident[]>([]);
  const pending = side ? pendingIncident(snapshot, side, unanswered) : null;
  const lostKeeperId = pending?.lostKeeperId;

  const report = useCallback(
    (incidents: readonly MatchIncident[]) => setUnanswered((current) => [...current, ...incidents]),
    [],
  );

  const takeChange = useCallback(
    (changed: MatchSnapshot) => {
      onSnapshotUpdate(changed);
      // While the goal is still empty the keeper is asked about whatever this list says.
      setUnanswered((current) => unansweredAfterAChange(current, lostKeeperId));
    },
    [onSnapshotUpdate, lostKeeperId],
  );

  async function putInGoal(playerId: string) {
    if (!side) return;
    try {
      takeChange(await sendMatchCommand({ PutInGoal: { side, player_id: playerId } }));
    } catch (refusal) {
      // Something else may have filled the goal meanwhile: the match itself says what is left.
      await rereadMatch(onSnapshotUpdate, onMatchGone);
      throw refusal;
    }
  }

  return { pending, report, takeChange, putInGoal, playOn: () => setUnanswered([]) };
}
