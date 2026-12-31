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

/** A failed notice lookup must leave the careers from get_saves available. */
export async function pendingSaveFiles(hasListedCopy: boolean) {
  let files: string[] = [];
  try {
    files = (await invoke<string[] | null>("get_unread_save_files")) ?? [];
    if (files.length === 0 || !hasListedCopy) return { unread: files, uncompared: [] };
    const pending = await invoke<string[]>("get_unread_save_files", { onlyUncompared: true });
    return {
      unread: files.filter((file) => !pending.includes(file)),
      uncompared: files.filter((file) => pending.includes(file)),
    };
  } catch (error) {
    console.error("Failed to fetch save file notices", error);
    return { unread: [], uncompared: files };
  }
}
