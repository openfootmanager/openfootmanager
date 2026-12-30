import { useState } from "react";

import { clubInCareer } from "../../hooks/useClubAnswer";
import type { GameStateData } from "../../store/gameStore";
import type { BoardWarning } from "../../store/generated/BoardWarning";

interface Heard {
  club: string | null;
  /** The warning last known at the club; a missing answer does not lift it. */
  known: BoardWarning;
  /** What the live region says of it. */
  said: BoardWarning;
}

/** What is known and said once the backend's answer for `club` is `warning`; null for no answer. */
function hear(heard: Heard, club: string | null, warning: BoardWarning | null): Heard {
  const last: Heard = heard.club === club ? heard : { club, known: "none", said: "none" };
  if (warning === null) {
    // Nothing is claimed while the answer is missing, and its return is then no news.
    return last.said === "none" ? last : { ...last, said: "none" };
  }
  // The board only ever gives a worse warning or lifts the one it gave.
  return warning === last.known ? last : { club, known: warning, said: warning };
}

/**
 * The board's warning for a live region to say: a new or a worse one at this club. The same warning
 * is not said again when the board's concern moves or an answer returns after a failure. `warning`
 * is null while the backend's answer is missing; another club or career starts with none.
 */
export function useWarningToAnnounce(
  gameState: GameStateData | null,
  warning: BoardWarning | null,
): BoardWarning {
  const [heard, setHeard] = useState<Heard>({ club: null, known: "none", said: "none" });
  const now = hear(heard, clubInCareer(gameState), warning);
  if (now !== heard) {
    setHeard(now);
  }
  return now.said;
}
