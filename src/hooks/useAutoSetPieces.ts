import { useEffect, useState } from "react";

import { autoSelectSetPieces } from "../services/squadService";
import type { AutoSetPieces } from "../store/generated/AutoSetPieces";

/**
 * The takers the backend would use for this starting eleven when none are assigned. It asks again
 * when the eleven changes or the squad `revision` does (the backend ranks on attributes, which move
 * with the days while the eleven stays put), and drops a late answer for an older one. `null` until
 * the first answer for this eleven. An older revision's picks stay shown until the new answer lands
 * (as `useFetchedSquad` keeps the previous squad) so the roles do not blink; they are display only,
 * never saved.
 */
export function useAutoSetPieces(playerIds: string[], revision?: unknown): AutoSetPieces | null {
  const [answer, setAnswer] = useState<{ key: string; picks: AutoSetPieces } | null>(null);
  // An id may hold any character (a package writes its own), so no separator is safe.
  const key = JSON.stringify(playerIds);

  useEffect(() => {
    const ids = JSON.parse(key) as string[];
    if (ids.length === 0) return;
    let cancelled = false;
    autoSelectSetPieces(ids)
      .then((picks) => {
        if (!cancelled) setAnswer({ key, picks });
      })
      .catch((error: unknown) => {
        console.error("Failed to read the automatic set-piece takers:", error);
      });
    return () => {
      cancelled = true;
    };
  }, [key, revision]);

  return answer?.key === key ? answer.picks : null;
}
