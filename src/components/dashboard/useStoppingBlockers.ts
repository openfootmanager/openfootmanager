import { type ClubAnswer, useClubAnswer } from "../../hooks/useClubAnswer";
import { getStoppingBlockers } from "../../services/advanceTimeService";
import type { GameStateData } from "../../store/gameStore";
import type { TimeBlocker } from "../../store/generated/TimeBlocker";

/**
 * What would stop an advance at the manager's club today, asked again when the game's revision
 * moves and not on an inbox edit, which keeps it. Nothing is asked without a club. An answer that
 * is settled and has no value could not be had, which is not the same as nothing to settle.
 */
export function useStoppingBlockers(gameState: GameStateData | null): ClubAnswer<TimeBlocker[]> {
  return useClubAnswer(
    gameState?.manager.team_id ? gameState : null,
    getStoppingBlockers,
    "what stops time",
    gameState?.revision ?? 0,
  );
}
