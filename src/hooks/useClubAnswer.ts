import { useEffect, useState } from "react";

import type { GameStateData } from "../store/gameStore";

/** The career and the club an answer belongs to; null with no game loaded. */
export function clubInCareer(gameState: GameStateData | null): string | null {
  return gameState
    ? JSON.stringify([gameState.career_token ?? 0, gameState.manager.team_id])
    : null;
}

export interface ClubAnswer<T> {
  /** What the backend last said; null until it has, and once the latest request has failed. */
  value: T | null;
  /** Whether a request has come back for the club, with an answer or a failure. */
  settled: boolean;
}

/**
 * What the backend says of the user at their club, asked again whenever `change` does: the game by
 * default, or a plain value for an answer that only some changes of the game can move. The last
 * answer stays while the next one is on its way, but only for the same club in the same career: a
 * manager who moves leaves the old club's behind for good, so coming back starts with none. A
 * failure drops it too, as what the backend would have said is not known.
 *
 * `ask` must be stable (a function of its module); `subject` names it when a request fails.
 */
export function useClubAnswer<T>(
  gameState: GameStateData | null,
  ask: () => Promise<T>,
  subject: string,
  change: unknown = gameState,
): ClubAnswer<T> {
  const club = clubInCareer(gameState);
  const [held, setHeld] = useState<{ club: string; value: T | null } | null>(null);
  const current = held !== null && held.club === club ? held : null;
  // Forgotten here and not only hidden: the manager may be back before the new club has answered.
  if (held !== current) {
    setHeld(null);
  }

  useEffect(() => {
    if (club === null) return undefined;
    let cancelled = false;
    void (async () => {
      try {
        const value = await ask();
        if (!cancelled) setHeld({ club, value });
      } catch (error: unknown) {
        console.error(`Failed to fetch ${subject}`, error);
        if (!cancelled) setHeld({ club, value: null });
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [change, club, ask, subject]);

  return { value: current?.value ?? null, settled: current !== null };
}
