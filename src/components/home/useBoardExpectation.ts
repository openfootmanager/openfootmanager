import { type ClubAnswer, useClubAnswer } from "../../hooks/useClubAnswer";
import { getBoardExpectation } from "../../services/boardService";
import type { GameStateData } from "../../store/gameStore";
import type { BoardExpectationView } from "../../store/generated/BoardExpectationView";

/**
 * What the board expects of the user's season, as the backend reads it. Asked again whenever the
 * game changes; its answer is null with no mandate set.
 */
export function useBoardExpectation(
  gameState: GameStateData | null,
): ClubAnswer<BoardExpectationView | null> {
  return useClubAnswer(gameState, getBoardExpectation, "the board's expectation");
}
