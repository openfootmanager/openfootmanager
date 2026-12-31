import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useRef, useState } from "react";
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
  const [loadFailure, setLoadFailure] = useState<{ reason: unknown } | null>(null);
  // The store orders game snapshots, but the save id, translations and route live outside it.
  const latestRequest = useRef(0);
  const load = useCallback(
    async (source: "open" | "refresh") => {
      const request = ++latestRequest.current;
      if (source === "open") setLoadFailure(null);
      try {
        const [stateResult, saveIdResult] = await Promise.allSettled([
          getActiveGame(),
          getActiveSaveId(),
        ]);
        if (request !== latestRequest.current) return;
        if (stateResult.status === "rejected") throw stateResult.reason;

        const activeState = stateResult.value;
        setLoadFailure(null);
        applyExtraTranslations(activeState.extra_translations);
        setGameState(activeState);
        setActiveSaveId(saveIdResult.status === "fulfilled" ? saveIdResult.value : null);

        const route = await routeForActiveCareer();
        if (request === latestRequest.current && route !== "/dashboard") navigate(route);
      } catch (reason) {
        if (request !== latestRequest.current) return;
        console.error("Failed to fetch game state:", reason);
        if (source === "open") {
          setLoadFailure({ reason });
          return;
        }
        // An external change can leave no active game at all.
        clearGame();
        navigate("/");
      }
    },
    [setGameState, clearGame, navigate],
  );

  useEffect(() => {
    if (!hasActiveGame) {
      navigate("/");
      return;
    }

    void load("open");
    return () => {
      latestRequest.current++;
    };
  }, [hasActiveGame, load, navigate]);

  useEffect(() => {
    if (!hasActiveGame) return;
    let listening = true;
    const unlisten = listen("game-state-changed", async () => {
      if (listening) await load("refresh");
    });
    return () => {
      listening = false;
      unlisten.then((fn) => fn());
    };
  }, [hasActiveGame, load]);

  return { activeSaveId, loadFailure, retry: () => load("open") };
}
