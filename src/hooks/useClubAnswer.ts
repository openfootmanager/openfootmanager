import { useEffect, useState } from "react";

import type { GameStateData } from "../store/gameStore";

/** The career and the club an answer belongs to; null with no game loaded. */
function clubInCareer(gameState: GameStateData | null): string | null {
  return gameState
    ? JSON.stringify([gameState.career_token ?? 0, gameState.manager.team_id])
    : null;
}

/**
 * What the backend says of the user at their club, asked again whenever the game changes. The last
 * answer stays while the next one is on its way, but only for the same club in the same career: a
 * manager who has moved never reads their old club's. Null until the club's first answer, once the
 * latest request has failed (what it would have said is not known), and with no game loaded.
 *
 * `ask` must be stable (a function of its module); `subject` names it when a request fails.
 */
export function useClubAnswer<T>(
  gameState: GameStateData | null,
  ask: () => Promise<T>,
  subject: string,
): T | null {
  const club = clubInCareer(gameState);
  const [answer, setAnswer] = useState<{ club: string; value: T } | null>(null);

  useEffect(() => {
    if (!gameState || club === null) return undefined;
    let cancelled = false;
    void (async () => {
      try {
        const value = await ask();
        if (!cancelled) setAnswer({ club, value });
      } catch (error: unknown) {
        console.error(`Failed to fetch ${subject}`, error);
        if (!cancelled) setAnswer(null);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [gameState, club, ask, subject]);

  return answer !== null && answer.club === club ? answer.value : null;
}
