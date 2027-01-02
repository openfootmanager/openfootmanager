import { useState } from "react";
import { useCareerBusy } from "../../hooks/useCareerBusy";
import { isSnapshotNotOlder } from "../../store/gameSnapshot";
import { useGameStore, type GameStateData } from "../../store/gameStore";
import { resolveCommandError } from "../../utils/backendI18n";

/** A queued edit can become unnecessary before it runs. Return undefined to skip the write. */
export type TrainingChange = (previous?: GameStateData) => Promise<GameStateData> | undefined;
export type TrainingSaveKind = "edit" | "rename";

interface PendingSave {
  epoch: number;
  request: Promise<GameStateData | undefined>;
}

/** Leaving Training unmounts the hook while its saves still run, so the next visit must queue behind them. */
let pending: PendingSave | null = null;

/** A rename can be submitted while another save is in flight. Its whole-list write
 * needs the last accepted game, including when an intervening change was refused. */
export function useTrainingSave(onGameUpdate?: (game: GameStateData) => void) {
  const { busy: isSaving, begin } = useCareerBusy();
  const careerEpoch = useGameStore((state) => state.careerEpoch);
  const [refusal, setRefusal] = useState<{ epoch: number; message: string } | null>(null);
  const error = refusal?.epoch === careerEpoch ? refusal.message : null;

  async function save(
    change: TrainingChange,
    kind: TrainingSaveKind = "edit",
    afterSave?: (game: GameStateData) => void,
  ) {
    const { careerEpoch: epoch, gameState } = useGameStore.getState();
    const teamId = gameState?.manager.team_id;
    const prior = pending?.epoch === epoch ? pending.request : null;
    function stale() {
      const current = useGameStore.getState();
      return current.careerEpoch !== epoch || current.gameState?.manager.team_id !== teamId;
    }
    // A rename queues on blur, so locking controls between mouse down and click would lose the click.
    const release = kind === "rename" ? undefined : begin();
    setRefusal(null);

    async function applyChange() {
      const previous = prior ? await prior : undefined;
      if (stale()) return;
      const held = useGameStore.getState().gameState;
      const latest = prior && held && isSnapshotNotOlder(previous, held) ? held : previous;
      try {
        const game = await change(latest);
        if (stale()) return;
        if (!game) return latest;
        // A refresh can overtake this reply. Keep both the store and the roster cache current.
        const refreshed = useGameStore.getState().gameState;
        if (refreshed && !isSnapshotNotOlder(refreshed, game)) return refreshed;
        onGameUpdate?.(game);
        afterSave?.(game);
        return game;
      } catch (reason) {
        if (stale()) return;
        setRefusal({ epoch, message: resolveCommandError(reason) });
        return latest;
      }
    }

    const request = applyChange();
    pending = { epoch, request };
    try {
      await request;
    } finally {
      if (pending?.request === request) pending = null;
      release?.();
    }
  }

  return { save, error, isSaving };
}
