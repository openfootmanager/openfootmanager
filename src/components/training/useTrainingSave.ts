import { useRef, useState } from "react";
import { isSnapshotNotOlder } from "../../store/gameSnapshot";
import { useGameStore, type GameStateData } from "../../store/gameStore";
import { resolveBackendError } from "../../utils/backendI18n";

export type TrainingChange = (previous?: GameStateData) => Promise<GameStateData>;

interface PendingSave {
  epoch: number;
  request: Promise<GameStateData | undefined>;
}

/** A rename can be submitted while another save is in flight. Its whole-list write
 * needs the last accepted game, including when an intervening change was refused. */
export function useTrainingSave(
  setIsSaving: (saving: boolean) => void,
  onGameUpdate?: (game: GameStateData) => void,
) {
  const [error, setError] = useState<string | null>(null);
  const pending = useRef<PendingSave | null>(null);

  async function save(change: TrainingChange, afterSave?: (game: GameStateData) => void) {
    const { careerEpoch: epoch, gameState } = useGameStore.getState();
    const teamId = gameState?.manager.team_id;
    const prior = pending.current?.epoch === epoch ? pending.current.request : null;
    function stale() {
      const current = useGameStore.getState();
      return current.careerEpoch !== epoch || current.gameState?.manager.team_id !== teamId;
    }
    setIsSaving(true);

    async function applyChange() {
      const previous = prior ? await prior : undefined;
      if (stale()) return;
      setError(null);
      const held = useGameStore.getState().gameState;
      const latest = previous && held && !isSnapshotNotOlder(held, previous) ? held : previous;
      try {
        const game = await change(latest);
        if (stale()) return;
        onGameUpdate?.(game);
        afterSave?.(game);
        return game;
      } catch (reason) {
        if (stale()) return;
        setError(resolveBackendError(reason));
        return latest;
      }
    }

    const request = applyChange();
    pending.current = { epoch, request };
    await request;
    if (pending.current?.request === request) {
      pending.current = null;
      setIsSaving(false);
    }
  }

  return { save, error };
}
