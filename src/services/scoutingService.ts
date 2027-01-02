import { invoke } from "@tauri-apps/api/core";

import type { GameStateData, ScoutedPlayerView } from "../store/gameStore";
import type { PotentialOpinion } from "../store/generated/PotentialOpinion";
import type { VisibleExpectedWage } from "../store/generated/VisibleExpectedWage";
import type { VisibleValue } from "../store/generated/VisibleValue";
import { invokeForCareer } from "./careerInvoke";

export interface StartYouthScoutingInput {
  scoutId: string;
  region?: string | null;
  objective?: string | null;
  targetPosition?: string | null;
}

/** What the manager's club knows about a player, as `ofm_core::player_knowledge` decides it. */
export type PlayerKnowledge =
  | { kind: "own" }
  | { kind: "known" }
  | { kind: "scouted"; scouted_on: string; current: boolean }
  | { kind: "unknown" };

export async function getPlayerKnowledge(
  playerIds: string[],
): Promise<Record<string, PlayerKnowledge>> {
  return invoke<Record<string, PlayerKnowledge>>("get_player_knowledge", { playerIds });
}

/** The weekly wage the club may see, as `ofm_core::player_knowledge::visible_wage` decides it. */
export type VisibleWage =
  | { kind: "exact"; weekly: number }
  | { kind: "approximate"; weekly: number }
  | { kind: "hidden" };

export async function getVisibleWage(playerId: string): Promise<VisibleWage | null> {
  return invoke<VisibleWage | null>("get_visible_wage", { playerId });
}

/**
 * The club's opinion of one player's potential (a range, never the number), as
 * `ofm_core::player_knowledge::potential_opinion` decides it; null when the club holds none.
 * For his profile only: no list carries potential.
 */
export async function getPotentialOpinion(playerId: string): Promise<PotentialOpinion | null> {
  return invoke<PotentialOpinion | null>("get_potential_opinion", { playerId });
}

/** The reporting scout's opinion of each prospect in a youth scouting report, by prospect id. */
export async function getYouthProspectOpinions(
  messageId: string,
): Promise<Record<string, PotentialOpinion>> {
  return invoke<Record<string, PotentialOpinion>>("get_youth_prospect_opinions", { messageId });
}

/** The value of each prospect in a youth scouting report as the club may see it, by prospect id. */
export async function getYouthProspectValues(
  messageId: string,
): Promise<Record<string, VisibleValue>> {
  return invoke<Record<string, VisibleValue>>("get_youth_prospect_values", { messageId });
}

/** The weekly wage of each prospect in a youth scouting report, as a range, by prospect id. */
export async function getYouthProspectWages(
  messageId: string,
): Promise<Record<string, VisibleExpectedWage>> {
  return invoke<Record<string, VisibleExpectedWage>>("get_youth_prospect_wages", { messageId });
}

export async function getScoutedReport(playerId: string): Promise<ScoutedPlayerView | null> {
  return invoke<ScoutedPlayerView | null>("get_scouted_report", { playerId });
}

export async function sendScout(scoutId: string, playerId: string): Promise<GameStateData> {
  return invokeForCareer<GameStateData>("send_scout", {
    scoutId,
    playerId,
  });
}

export async function startYouthScouting(input: StartYouthScoutingInput): Promise<GameStateData> {
  return invokeForCareer<GameStateData>("start_youth_scouting", {
    scoutId: input.scoutId,
    region: input.region ?? null,
    objective: input.objective ?? null,
    targetPosition: input.targetPosition ?? null,
  });
}

export async function cancelYouthScouting(assignmentId: string): Promise<GameStateData> {
  return invokeForCareer<GameStateData>("cancel_youth_scouting", {
    assignmentId,
  });
}

export async function reassignYouthScouting(
  assignmentId: string,
  scoutId: string,
): Promise<GameStateData> {
  return invokeForCareer<GameStateData>("reassign_youth_scouting", {
    assignmentId,
    scoutId,
  });
}
