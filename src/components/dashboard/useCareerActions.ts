import { getCurrentWindow } from "@tauri-apps/api/window";
import { useCallback, useEffect, useRef, useState } from "react";
import type { NavigateFunction } from "react-router-dom";

import { exitToMenu, saveGame } from "../../services/sessionService";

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

  const handleSave = useCallback(async () => {
    setIsSaving(true);
    setSaveError(null);
    setSaveFlash(false);
    try {
      await saveGame();
      markClean();
      setSaveFlash(true);
    } catch (err) {
      console.error("Failed to save:", err);
      setSaveError(err);
    } finally {
      setIsSaving(false);
    }
  }, [markClean]);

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

  const handleCloseQuit = async (save: boolean) => {
    setShowCloseConfirm(false);
    setSaveError(null);
    if (save) {
      try {
        await saveGame();
        markClean();
      } catch (err) {
        console.error("Auto-save on close failed:", err);
        setSaveError(err);
        return;
      }
    }
    isClosingRef.current = true;
    try {
      await getCurrentWindow().destroy();
    } catch (err) {
      isClosingRef.current = false;
      setSaveError(err);
    }
  };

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
    saveButton: { isSaving, saveFlash, onSave: handleSave },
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
