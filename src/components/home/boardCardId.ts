import type { BoardObjective } from "../../store/gameStore";
import type { BoardExpectationView } from "../../store/generated/BoardExpectationView";

/** The board's card on Home, for what leads the player to it (the dashboard's board warning). */
export const BOARD_CARD_ID = "home-board-card";

/** Whether Home has a board card to draw: the board has set a target, now or on an older save. */
export function hasBoardCard(
  expectation: BoardExpectationView | null,
  objectives: readonly BoardObjective[],
): boolean {
  return expectation !== null || objectives.length > 0;
}
