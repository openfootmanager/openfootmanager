import { Channel, invoke } from "@tauri-apps/api/core";

import type { MissedDaysProgress } from "../store/generated/MissedDaysProgress";
import type { GameStateData } from "../store/types";

/** The backend's verdict on where the active career stands; the frontend only routes on it. */
export type CareerStage = "awaitingClub" | "unemployed" | "employed";

export function getCareerStage(): Promise<CareerStage> {
  return invoke<CareerStage>("get_career_stage");
}

/**
 * Where to send the player once a game is active. A career that has not taken its first club goes
 * to team selection; every other state, and any failure to ask, goes to the dashboard so the
 * player is never left without a screen.
 */
export async function routeForActiveCareer(): Promise<"/select-team" | "/dashboard"> {
  try {
    return (await getCareerStage()) === "awaitingClub" ? "/select-team" : "/dashboard";
  } catch {
    return "/dashboard";
  }
}

/**
 * The translation key of what is wrong with a manager's date of birth on the day a career opens,
 * or `null` when it will do. The backend owns the age rule and the opening date (1 June in a World
 * Cup summer, 1 July otherwise, 120 days later mid-season); the form only shows the answer.
 */
export function validateManagerDob(
  dob: string,
  startYear: number,
  startPhase: string,
): Promise<string | null> {
  return invoke<string | null>("validate_manager_dob", { dob, startYear, startPhase });
}

/** Who the manager is, and the world the career opens in. */
export interface NewGameChoice {
  firstName: string;
  lastName: string;
  dob: string;
  nationality: string;
  startupOptions: { startYear: number; startPhase: string; historyDepthYears: number };
  packageIds?: string[];
}

/**
 * Creates the manager and the world, with no club chosen yet. `onPastDay` hears of each day of the
 * seasons before the career, as the backend plays them; a world without a past never calls it, and
 * nothing calls it once this has settled.
 */
export function startNewGame(
  choice: NewGameChoice,
  onPastDay: (progress: MissedDaysProgress) => void,
): Promise<GameStateData> {
  return invokeHearingMissedDays<GameStateData>("start_new_game", { ...choice }, onPastDay);
}

/** The club a career begins at, and what the player follows besides that club's own football. */
export interface ClubChoice {
  teamId: string;
  followedRegionIds: string[];
  followedCompetitionIds: string[];
}

/**
 * Begins the career at the chosen club. `onMissedDay` hears of each day the career opened too late
 * for, as the backend plays its matches; a career that missed none never calls it, and nothing
 * calls it once this has settled.
 */
export function selectTeam(
  choice: ClubChoice,
  onMissedDay: (progress: MissedDaysProgress) => void,
): Promise<GameStateData> {
  return invokeHearingMissedDays<GameStateData>("select_team", { ...choice }, onMissedDay);
}

/**
 * Loads a save as the active career, and returns its manager's name. `onMissedDay` hears of each day
 * whose matches the save missed, as the backend plays them; a save that missed none never calls it,
 * and nothing calls it once this has settled.
 */
export function loadGame(
  saveId: string,
  onMissedDay: (progress: MissedDaysProgress) => void,
): Promise<string> {
  return invokeHearingMissedDays<string>("load_game", { saveId }, onMissedDay);
}

/** Calls a command that reports the days it plays on its `onProgress` channel, until it settles. */
async function invokeHearingMissedDays<Answer>(
  command: string,
  args: Record<string, unknown>,
  onMissedDay: (progress: MissedDaysProgress) => void,
): Promise<Answer> {
  const onProgress = new Channel<MissedDaysProgress>(onMissedDay);
  try {
    return await invoke<Answer>(command, { ...args, onProgress });
  } finally {
    onProgress.onmessage = () => {};
  }
}
