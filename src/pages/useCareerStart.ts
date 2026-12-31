import { useState } from "react";
import { useTranslation } from "react-i18next";

import { showError } from "../lib/errorDialog";
import { type ClubChoice, selectTeam } from "../services/careerService";
import { prewarmManagerSquadPortraits } from "../services/portraitService";
import type { GameStateData } from "../store/gameStore";
import type { MissedDaysProgress } from "../store/generated/MissedDaysProgress";
import { resolveBackendError } from "../utils/backendI18n";

interface UseCareerStartArgs {
  setGameState: (game: GameStateData) => void;
  setGameActive: (active: boolean, managerName: string) => void;
  navigate: (path: string) => void;
}

/** Begins the career at the club the player chose, and says how far its missed matches have got. */
export function useCareerStart({ setGameState, setGameActive, navigate }: UseCareerStartArgs) {
  const { t } = useTranslation();
  const [isConfirming, setIsConfirming] = useState(false);
  // Null until the backend plays a day the career missed, which for many careers is never.
  const [missedDays, setMissedDays] = useState<MissedDaysProgress | null>(null);

  const startCareer = async (choice: ClubChoice) => {
    if (isConfirming) return;
    setIsConfirming(true);
    try {
      const updatedGame = await selectTeam(choice, setMissedDays);
      try {
        await prewarmManagerSquadPortraits(updatedGame);
      } catch (portraitError) {
        console.warn("Portrait prewarm failed after team selection:", portraitError);
      }
      setGameState(updatedGame);
      setGameActive(true, updatedGame.manager.display_name);
      navigate("/dashboard");
    } catch (error) {
      console.error("Failed to select team:", error);
      setMissedDays(null);
      await showError(
        t("errors.title"),
        t("teamSelect.failedToSelectTeam", { error: resolveBackendError(error) }),
      );
    } finally {
      setIsConfirming(false);
    }
  };

  return { isConfirming, missedDays, startCareer };
}
