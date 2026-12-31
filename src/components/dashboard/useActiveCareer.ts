import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useState } from "react";
import type { NavigateFunction } from "react-router-dom";

import { applyExtraTranslations } from "../../lib/extraTranslations";
import { routeForActiveCareer } from "../../services/careerService";
import { getActiveGame, getActiveSaveId } from "../../services/sessionService";
import type { GameStateData } from "../../store/gameStore";

export function useActiveCareer(
  hasActiveGame: boolean,
  setGameState: (state: GameStateData) => void,
  clearGame: () => void,
  navigate: NavigateFunction,
) {
  const [activeSaveId, setActiveSaveId] = useState<string | null>(null);
  const loadActiveGameState = useCallback(async () => {
    const [stateResult, saveIdResult] = await Promise.allSettled([
      getActiveGame(),
      getActiveSaveId(),
    ]);

    if (stateResult.status === "rejected") {
      throw stateResult.reason;
    }

    const activeState = stateResult.value;
    applyExtraTranslations(activeState.extra_translations);
    setGameState(activeState);

    if (saveIdResult.status === "fulfilled") {
      setActiveSaveId(saveIdResult.value);
    } else {
      setActiveSaveId(null);
    }

    const route = await routeForActiveCareer();
    if (route !== "/dashboard") {
      navigate(route);
    }
  }, [setGameState, navigate]);

  useEffect(() => {
    if (!hasActiveGame) {
      navigate("/");
      return;
    }

    const fetchState = async () => {
      try {
        await loadActiveGameState();
      } catch (err) {
        console.error("Failed to fetch game state:", err);
      }
    };

    fetchState();
  }, [hasActiveGame, loadActiveGameState, navigate]);

  // A change outside this window can replace the career or leave no game at all.
  useEffect(() => {
    const unlisten = listen("game-state-changed", async () => {
      try {
        await loadActiveGameState();
      } catch {
        clearGame();
        navigate("/");
      }
    });
    return () => {
      unlisten.then((fn) => fn());
    };
  }, [loadActiveGameState, clearGame, navigate]);

  return activeSaveId;
}
