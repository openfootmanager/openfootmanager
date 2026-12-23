import { invoke } from "@tauri-apps/api/core";

import type { CareersPlayedOnThere } from "../store/generated/CareersPlayedOnThere";
import type { DeleteHereOutcome } from "../store/generated/DeleteHereOutcome";

/**
 * The careers here that the other build has played on since it copied them, and which build that
 * is, or `null` when no other build has saves on this machine (#583, slice E2-2).
 */
export function careersPlayedOnThere(): Promise<CareersPlayedOnThere | null> {
  return invoke<CareersPlayedOnThere | null>("careers_played_on_there");
}

/**
 * Delete one such career here. The backend checks it again first: a career open in this window, or
 * one no longer behind the other build, stays, and the outcome says which.
 */
export function deleteCareerPlayedOnThere(saveId: string): Promise<DeleteHereOutcome> {
  return invoke<DeleteHereOutcome>("delete_career_played_on_there", { saveId });
}
