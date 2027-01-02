import { type ClubAnswer, useClubAnswer } from "../../hooks/useClubAnswer";
import { getManagerStanding } from "../../services/managersService";
import type { GameStateData } from "../../store/gameStore";
import type { ManagerStanding } from "../../store/generated/ManagerStanding";

/**
 * The board's and the fans' view of the user's manager, as the backend words it. Asked again
 * whenever the game changes.
 */
export function useManagerStanding(gameState: GameStateData | null): ClubAnswer<ManagerStanding> {
  return useClubAnswer(gameState, getManagerStanding, "the manager's standing");
}
