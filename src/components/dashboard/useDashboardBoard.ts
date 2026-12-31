import type { GameStateData } from "../../store/gameStore";
import { isSeasonComplete } from "../../lib/seasonContext";
import { useBoardExpectation } from "../home/useBoardExpectation";
import { useManagerStanding } from "../manager/useManagerStanding";
import { useSeasonTransition } from "./useSeasonTransition";
import { useWarningToAnnounce } from "./useWarningToAnnounce";

export function useDashboardBoard(gameState: GameStateData | null) {
  // Asked once here for the alert and for the tab that shows them, so the two never disagree.
  const standingAnswer = useManagerStanding(gameState);
  const expectationAnswer = useBoardExpectation(gameState);
  const managerStanding = standingAnswer.value;
  const boardExpectation = expectationAnswer.value;
  const warningToAnnounce = useWarningToAnnounce(gameState, managerStanding?.warning ?? null);
  const { transition: seasonTransition, changeTransition: changeSeasonTransition } =
    useSeasonTransition(gameState?.career_token ?? 0);

  // The backend decides this, because it is the same answer
  // `advance_to_next_season` enforces before it will roll the season over.
  // Deriving it here from `competitions[0]` asked whichever competition sorted
  // first, a foreign league on another calendar, so an English career whose
  // season ended in April waited on an Argentine Apertura running to October,
  // the end-of-season screen never appeared, and the player could not continue.
  const seasonComplete = gameState ? isSeasonComplete(gameState) : false;

  return {
    warningToAnnounce,
    changeSeasonTransition,
    home: {
      seasonComplete,
      seasonTransition,
      managerStanding,
      boardExpectation,
      boardSettled: standingAnswer.settled && expectationAnswer.settled,
    },
  };
}
