import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useRef, useState } from "react";
import type { NavigateFunction } from "react-router-dom";

import { exitToMenu, saveGame } from "../../services/sessionService";
import { useGameStore } from "../../store/gameStore";

export function useCareerActions(
  isDirty: boolean,
  markClean: () => void,
  clearGame: () => void,
  navigate: NavigateFunction,
  setSaveError: (error: unknown) => void,
) {
  const [isSaving, setIsSaving] = useState(false);
  const [saveFlash, setSaveFlash] = useState(false);
  const [showExitConfirm, setShowExitConfirm] = useState(false);
  const [isExitingToMenu, setIsExitingToMenu] = useState(false);

  const [showCloseConfirm, setShowCloseConfirm] = useState(false);
  const isClosingRef = useRef(false);
  useEffect(() => {
    const appWindow = getCurrentWindow();
    const unlisten = appWindow.onCloseRequested(async (event) => {
      if (isClosingRef.current) return;
      if (isDirty) {
        event.preventDefault();
        setShowCloseConfirm(true);
      }
    });
    return () => {
      unlisten.then((fn) => fn());
    };
  }, [isDirty]);

  useEffect(() => {
    if (!saveFlash) return;
    const timer = setTimeout(() => setSaveFlash(false), 2000);
    return () => clearTimeout(timer);
  }, [saveFlash]);

  async function saveCareer(afterSave: "stay" | "quit") {
    setIsSaving(true);
    setSaveError(null);
    setSaveFlash(false);
    try {
      // Inbox edits replace the snapshot without changing its career token or revision.
      const snapshot = useGameStore.getState().gameState;
      await saveGame();
      if (useGameStore.getState().gameState !== snapshot) {
        setSaveError("dashboard.changedDuringSave");
        return;
      }
      markClean();
      if (afterSave === "quit") await destroyWindow();
      else setSaveFlash(true);
    } catch (err) {
      console.error("Failed to save:", err);
      setSaveError(err);
    } finally {
      setIsSaving(false);
    }
  }

  const handleCloseQuit = (save: boolean) => {
    setShowCloseConfirm(false);
    setSaveError(null);
    return save ? saveCareer("quit") : destroyWindow();
  };

  async function destroyWindow() {
    isClosingRef.current = true;
    try {
      await getCurrentWindow().destroy();
    } catch (err) {
      console.error("Failed to close the window:", err);
      isClosingRef.current = false;
      setSaveError(err);
    }
  }

  const handleExitToMenu = async () => {
    if (isExitingToMenu) {
      return;
    }

    setIsExitingToMenu(true);
    setSaveError(null);
    try {
      await exitToMenu();
      clearGame();
      navigate("/");
    } catch (err) {
      console.error("Failed to exit:", err);
      setSaveError(err);
    } finally {
      setIsExitingToMenu(false);
    }
  };

  function onExitClick() {
    if (!isExitingToMenu) {
      setShowExitConfirm(true);
    }
  }

  return {
    saveButton: { isSaving, saveFlash, onSave: () => saveCareer("stay") },
    onExitClick,
    confirmations: {
      handleExitToMenu,
      handleCloseQuit,
      isExitingToMenu,
      setShowCloseConfirm,
      setShowExitConfirm,
      showCloseConfirm,
      showExitConfirm,
    },
  };
}
