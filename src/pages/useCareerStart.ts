import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { ShowMissedDays } from "../components/teamSelection/MissedDaysBar";
import { showError } from "../lib/errorDialog";
import { type ClubChoice, selectTeam } from "../services/careerService";
import { prewarmManagerSquadPortraits } from "../services/portraitService";
import type { GameStateData } from "../store/gameStore";
import { resolveBackendError } from "../utils/backendI18n";

interface UseCareerStartArgs {
  setGameState: (game: GameStateData) => void;
  setGameActive: (active: boolean) => void;
  navigate: (path: string) => void;
}

/**
 * Begins the career at the club the player chose, and tells the bar that holds `showMissedDays` how
 * far its missed matches have got.
 */
export function useCareerStart({ setGameState, setGameActive, navigate }: UseCareerStartArgs) {
  const { t } = useTranslation();
  const [isConfirming, setIsConfirming] = useState(false);
  const showMissedDays = useRef<ShowMissedDays>(null);

  const startCareer = async (choice: ClubChoice) => {
    if (isConfirming) return;
    setIsConfirming(true);
    try {
      const updatedGame = await selectTeam(choice, (progress) =>
        showMissedDays.current?.(progress),
      );
      try {
        await prewarmManagerSquadPortraits(updatedGame);
      } catch (portraitError) {
        console.warn("Portrait prewarm failed after team selection:", portraitError);
      }
      setGameState(updatedGame);
      setGameActive(true);
      navigate("/dashboard");
    } catch (error) {
      console.error("Failed to select team:", error);
      showMissedDays.current?.(null);
      await showError(
        t("errors.title"),
        t("teamSelect.failedToSelectTeam", { error: resolveBackendError(error) }),
      );
    } finally {
      setIsConfirming(false);
    }
  };

  return { isConfirming, showMissedDays, startCareer };
}
