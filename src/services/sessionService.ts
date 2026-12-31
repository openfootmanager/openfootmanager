import type { ClearSavesReport } from "../store/generated/ClearSavesReport";
import type { GameStateData } from "../store/types";
import { invoke } from "@tauri-apps/api/core";
import { invokeForCareer } from "./careerInvoke";

export function getActiveGame(): Promise<GameStateData> {
  return invoke("get_active_game");
}

export function getActiveSaveId(): Promise<string | null> {
  return invoke("get_active_save_id");
}

export function clearAllSaves(): Promise<ClearSavesReport> {
  return invoke<ClearSavesReport>("clear_all_saves");
}

export function saveGame(): Promise<void> {
  return invokeForCareer("save_game");
}

export function exitToMenu(): Promise<void> {
  return invoke("exit_to_menu");
}
