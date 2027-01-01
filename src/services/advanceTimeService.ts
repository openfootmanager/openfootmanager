import { invoke } from "@tauri-apps/api/core";

import type { GameStateData } from "../store/gameStore";
import type { AdvanceTimeWithModeResponse as GeneratedAdvanceTimeWithModeResponse } from "../store/generated/AdvanceTimeWithModeResponse";
import type { Game } from "../store/generated/Game";
import type { OneDayResponse as GeneratedOneDayResponse } from "../store/generated/OneDayResponse";
import type { SkipResponse } from "../store/generated/SkipResponse";
import type { TimeBlocker } from "../store/generated/TimeBlocker";
import { invokeForCareer } from "./careerInvoke";

/**
 * A generated reply with its game as the store types it. Each ending of the reply is changed on its
 * own, because `Omit` on the whole union would keep only the fields that every ending has.
 */
type WithStoreGame<Reply> = Reply extends { game: Game }
  ? Omit<Reply, "game"> & { game: GameStateData }
  : Reply;

export type AdvanceTimeWithModeResponse = WithStoreGame<GeneratedAdvanceTimeWithModeResponse>;
export type SkipToMatchDayResponse = WithStoreGame<SkipResponse>;
/** Per-day response used by the digest feed loop. */
export type OneDayResponse = WithStoreGame<GeneratedOneDayResponse>;

export async function advanceTimeWithMode(mode: string): Promise<AdvanceTimeWithModeResponse> {
  return invokeForCareer<AdvanceTimeWithModeResponse>("advance_time_with_mode", { mode });
}

/**
 * What would stop an advance today, as the backend decides it. It fails when that cannot be told:
 * a caller that shows the list must not read a missing answer as nothing to settle.
 */
export async function getStoppingBlockers(): Promise<TimeBlocker[]> {
  return invoke<TimeBlocker[]>("check_blocking_actions");
}

/** The same, asked before an advance: a check that fails lists nothing and does not hold it up. */
export async function checkBlockingActions(logContext: string): Promise<TimeBlocker[]> {
  try {
    const blockers = await getStoppingBlockers();
    console.info(`[useAdvanceTime] ${logContext}:blockers`, {
      count: blockers.length,
      blockers,
    });
    return blockers;
  } catch (err) {
    console.warn(`[useAdvanceTime] ${logContext}:blockerCheckFailed`, err);
    return [];
  }
}

export async function skipToMatchDay(): Promise<SkipToMatchDayResponse> {
  return invokeForCareer<SkipToMatchDayResponse>("skip_to_match_day");
}

/**
 * Advance exactly one day. Stop conditions (match today, blocker) are checked
 * *before* advancing so the frontend digest loop can surface per-day events
 * without ever auto-simulating the user's own match.
 */
export async function advanceOneDay(): Promise<OneDayResponse> {
  return invokeForCareer<OneDayResponse>("advance_one_day");
}
