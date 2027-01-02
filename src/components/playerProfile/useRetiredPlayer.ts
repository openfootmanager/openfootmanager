import { useEffect, useState } from "react";

import { fetchRetiredPlayer } from "../../services/retireesService";
import type { GamePlayerData } from "../../store/types";

/**
 * A retired player who is no longer in the roster. Pass `null` when the player is
 * already in the roster, or when nobody is selected: nothing is fetched then.
 *
 * Read again when the game's date moves, since his age does; the last answer stays until then.
 */
export function useRetiredPlayer(
  playerId: string | null,
  gameDate: string | null,
): GamePlayerData | null {
  const [loaded, setLoaded] = useState<GamePlayerData | null>(null);

  useEffect(() => {
    if (playerId === null) return;
    let cancelled = false;
    fetchRetiredPlayer(playerId)
      .then((player) => {
        if (!cancelled) setLoaded(player);
      })
      // Someone else's answer is not shown under this id, and his own is still good.
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [playerId, gameDate]);

  return playerId !== null && loaded?.id === playerId ? loaded : null;
}
