import { useState } from "react";

import { currentCareerToken } from "../../services/careerInvoke";
import type { SeasonTransition } from "../EndOfSeasonScreen";

/**
 * The rollover's ceremony and new-season screen, while they stand in Home's place. The dashboard
 * holds it, above the tabs: it must outlast the game update that starts the next season, and a
 * profile opened over it. It belongs to the career it was reached in, so another career loaded
 * meanwhile never shows it.
 */
export function useSeasonTransition(careerToken: number) {
  const [held, setHeld] = useState<{ careerToken: number; transition: SeasonTransition } | null>(
    null,
  );

  const changeTransition = (transition: SeasonTransition | null) => {
    // A rollover that answers after its career was replaced must not touch the new one's.
    if (currentCareerToken() !== careerToken) return;
    setHeld(transition && { careerToken, transition });
  };

  return {
    transition: held?.careerToken === careerToken ? held.transition : null,
    changeTransition,
  };
}
