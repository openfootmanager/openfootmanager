import { useState } from "react";
import type { GameStateData } from "../../store/gameStore";
import { resolveBackendError } from "../../utils/backendI18n";

/** The controls read their selection from the last game the backend accepted. */
export function useTrainingSave(
  setIsSaving: (saving: boolean) => void,
  onGameUpdate?: (game: GameStateData) => void,
) {
  const [error, setError] = useState<string | null>(null);

  async function save(
    change: () => Promise<GameStateData>,
    afterSave?: (game: GameStateData) => void,
  ) {
    setError(null);
    setIsSaving(true);
    try {
      const game = await change();
      onGameUpdate?.(game);
      afterSave?.(game);
    } catch (reason) {
      setError(resolveBackendError(reason));
    } finally {
      setIsSaving(false);
    }
  }

  return { save, error };
}
