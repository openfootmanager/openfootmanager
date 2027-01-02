import { useEffect, useRef, useState } from "react";

import type { GameStateData } from "../../store/gameStore";
import {
  getBackgroundPortraitPrewarmKey,
  queueBackgroundPortraitPrewarm,
} from "../../services/portraitService";
import {
  isOnboardingPageTab,
  loadVisitedOnboardingTabs,
  saveVisitedOnboardingTabs,
} from "../home/HomeTab.helpers";

function usePortraitPrewarm(gameState: GameStateData | null) {
  const latestGameStateRef = useRef<GameStateData | null>(null);
  latestGameStateRef.current = gameState ?? null;
  const backgroundPortraitPrewarmKey = gameState
    ? getBackgroundPortraitPrewarmKey(gameState)
    : null;

  useEffect(() => {
    if (!backgroundPortraitPrewarmKey) {
      return;
    }

    const currentGameState = latestGameStateRef.current;
    if (!currentGameState) {
      return;
    }

    return queueBackgroundPortraitPrewarm(currentGameState);
  }, [backgroundPortraitPrewarmKey]);
}

export function useDashboardPageVisits(
  gameState: GameStateData | null,
  activeSaveId: string | null,
  activeTab: string,
) {
  const [visitedOnboardingTabs, setVisitedOnboardingTabs] = useState<Set<string>>(
    new Set<string>(),
  );

  useEffect(() => {
    if (!gameState) {
      setVisitedOnboardingTabs(new Set<string>());
      return;
    }

    setVisitedOnboardingTabs(loadVisitedOnboardingTabs(gameState, undefined, activeSaveId));
  }, [gameState, activeSaveId]);

  // Preserve mount order: restore the save's history, queue portraits, then record this page.
  usePortraitPrewarm(gameState);

  useEffect(() => {
    if (!isOnboardingPageTab(activeTab)) {
      return;
    }

    if (!gameState) {
      return;
    }

    setVisitedOnboardingTabs((currentTabs) => {
      if (currentTabs.has(activeTab)) {
        return currentTabs;
      }

      const nextTabs = new Set(currentTabs);
      nextTabs.add(activeTab);
      saveVisitedOnboardingTabs(gameState, nextTabs, undefined, activeSaveId);
      return nextTabs;
    });
  }, [activeSaveId, gameState, activeTab]);

  return visitedOnboardingTabs;
}
