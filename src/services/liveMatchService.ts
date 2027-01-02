import { invoke } from "@tauri-apps/api/core";

import type { LiveClubStatus } from "../store/generated/LiveClubStatus";
import type { PlayerRole } from "../store/types";
import type { MatchSnapshot, MinuteResult } from "../store/liveMatchTypes";
import { invokeForCareer } from "./careerInvoke";

/**
 * Plays the live match on by `minutes`. In a penalty shootout a "minute" is one kick. The engine
 * stops a batch early on entering a phase that needs the manager, so a half time, a shootout or the
 * final whistle is always the last result. It writes the game, so it carries the career token.
 */
export async function stepLiveMatch(minutes: number): Promise<MinuteResult[]> {
  return invokeForCareer<MinuteResult[]>("step_live_match", { minutes });
}

/**
 * Before kick-off, fields the eleven the backend's match-day rule picks for the user's side, each
 * player in his slot, and answers with the match as it then stands. Refused once it has kicked off.
 */
export async function autoSelectMatchEleven(): Promise<MatchSnapshot> {
  return invokeForCareer<MatchSnapshot>("auto_select_match_eleven");
}

/** The live match as it stands: teams, score, events and, in a shootout, its tally. */
export async function getMatchSnapshot(): Promise<MatchSnapshot> {
  return invoke<MatchSnapshot>("get_match_snapshot");
}

/**
 * How the user's own players stand in the live match, by player id: each one's condition as the
 * backend's one band rule gives it (band, word, tone) and the club's morale for him. Empty when
 * the user only watches (`ofm_core::live_player_status`).
 */
export async function getLivePlayerStatus(): Promise<LiveClubStatus> {
  return invoke<LiveClubStatus>("get_live_player_status");
}

/**
 * The side the user manages in the live match the backend holds, or `null` when they only watch it
 * (a spectator match, or one between two other clubs). The snapshot does not say.
 */
export async function getLiveMatchUserSide(): Promise<"Home" | "Away" | null> {
  return invoke<"Home" | "Away" | null>("get_live_match_user_side");
}

/** One substitution lined up: the starter coming off and the bench player replacing him. */
export interface SwapPair {
  offId: string;
  onId: string;
}

/**
 * The role each of the user's lined-up substitutions would leave its substitute with, in the order
 * they would be made: a later swap meets the state the earlier ones leave. `null` for a swap the
 * substitution would refuse, and for each after it. Asks; changes nothing.
 */
export async function getRolesAfterSubstitutions(
  swaps: readonly SwapPair[],
): Promise<(PlayerRole | null)[]> {
  // The command's own field names (`StagedSwap`, camelCase), not the screen's.
  return invoke<(PlayerRole | null)[]>("get_roles_after_substitutions", {
    swaps: swaps.map(({ offId, onId }) => ({ playerOffId: offId, playerOnId: onId })),
  });
}
