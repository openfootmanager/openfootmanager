import { invoke } from "@tauri-apps/api/core";

import type { GameStateData, PlayerData, TeamMatchRolesData } from "../store/gameStore";
import type { AutoSetPieces } from "../store/generated/AutoSetPieces";
import type { MoraleStatus } from "../store/generated/MoraleStatus";
import type { PlayerTier } from "../store/generated/PlayerTier";
import type {
  ConditionStatus,
  PlayerRole,
  PlayerSquadRole,
  TacticsPhaseSettings,
} from "../store/types";
import type { TacticsLineup } from "../store/generated/TacticsLineup";
import { invokeForCareer } from "./careerInvoke";

/** The backend's tier names (ofm_core's PlayerTier, generated), for players and, per role, staff. */
export type RatingTier = PlayerTier;

/** The tier of every rating from 0 to 99, indexed by rating: the backend's one rule, no game needed. */
export async function getRatingTiers(): Promise<RatingTier[]> {
  return invoke<RatingTier[]>("get_rating_tiers");
}

/** The band of every condition from 0 to 100, indexed by condition: the backend's one rule. */
export async function getConditionBands(): Promise<ConditionStatus[]> {
  return invoke<ConditionStatus[]>("get_condition_bands");
}

export async function getMoraleBands(): Promise<MoraleStatus[]> {
  return invoke<MoraleStatus[]>("get_morale_bands");
}

export async function getSquad(teamId: string): Promise<PlayerData[]> {
  return invoke<PlayerData[]>("get_squad", { teamId });
}

/**
 * The side the manager's club will field (`ofm_core::tactics_lineup`): the eleven slot by slot,
 * the bench and the rest, as the match itself picks them.
 */
export async function getTacticsLineup(): Promise<TacticsLineup> {
  return invoke<TacticsLineup>("get_tactics_lineup");
}

/** How fit the squad is, as the staff's warnings read it: healthy first-team players only. */
export interface SquadFitness {
  players: number;
  /** Null when there is no healthy first-team player to average. */
  average_condition: number | null;
  /** Rounded first-team morale, including injured seniors. */
  average_morale: number | null;
  /** The band of the rounded average, to paint it with; null with no average. */
  average_status: ConditionStatus | null;
  /** Players below 40, the critical ones among them. */
  exhausted_count: number;
  /** Players below 25. */
  critical_count: number;
  /** What the staff say about these figures, as loudly as their inbox message; null for nothing. */
  warning: "Warning" | "Critical" | null;
  /** Every player of the club by id, the injured and the academy included. */
  statuses: Record<string, ConditionStatus>;
}

/** The user's squad fitness; null when the user has no club. */
export async function getSquadFitness(): Promise<SquadFitness | null> {
  return invoke<SquadFitness | null>("get_squad_fitness");
}

/**
 * The takers the match would use for these players when none are assigned, and the order the backend
 * puts the players in for each job.
 */
export async function autoSelectSetPieces(playerIds: string[]): Promise<AutoSetPieces> {
  return invoke<AutoSetPieces>("auto_select_set_pieces", { playerIds });
}

export async function setPlayerSquadRole(
  playerId: string,
  squadRole: PlayerSquadRole,
): Promise<GameStateData> {
  return invokeForCareer<GameStateData>("set_player_squad_role", {
    playerId,
    squadRole,
  });
}

export async function setStartingXi(playerIds: string[]): Promise<GameStateData> {
  return invokeForCareer<GameStateData>("set_starting_xi", { playerIds });
}

/**
 * Sends a starter to the bench. The backend picks who takes his slot, by the rule the match uses,
 * and saves the eleven.
 */
export async function benchStarter(playerId: string): Promise<GameStateData> {
  return invokeForCareer<GameStateData>("bench_starter", { playerId });
}

/** Moves one slot of the formation to another position of its line (`set_slot_position`). */
export async function setSlotPosition(slotIndex: number, position: string): Promise<GameStateData> {
  return invokeForCareer<GameStateData>("set_slot_position", { slotIndex, position });
}

export async function setFormation(formation: string): Promise<GameStateData> {
  return invokeForCareer<GameStateData>("set_formation", { formation });
}

export async function setPlayStyle(playStyle: string): Promise<GameStateData> {
  return invokeForCareer<GameStateData>("set_play_style", { playStyle });
}

export async function setTeamMatchRoles(matchRoles: TeamMatchRolesData): Promise<GameStateData> {
  return invokeForCareer<GameStateData>("set_team_match_roles", { matchRoles });
}

export async function setPlayerRole(
  playerId: string,
  role: PlayerRole | null,
): Promise<GameStateData> {
  return invokeForCareer<GameStateData>("set_player_role", {
    playerId,
    role: role ?? undefined,
  });
}

/**
 * Pick a whole tactic preset: formation, play style and the phase blueprint
 * that style implies, in one atomic backend call.
 */
export async function applyTacticPreset(
  formation: string,
  playStyle: string,
  keepInstructions = false,
): Promise<GameStateData> {
  // `keepInstructions` takes the preset's formation and play style only, in the same one write.
  return invokeForCareer<GameStateData>("apply_tactic_preset", {
    formation,
    playStyle,
    ...(keepInstructions ? { keepInstructions: true } : {}),
  });
}

/**
 * Whether the user's phase dials differ from a play style's blueprint: their own style's, or, given
 * `playStyle`, the one a preset of that style would put in their place.
 */
export async function getTacticsBlueprintStatus(
  playStyle?: string,
): Promise<{ modified: boolean }> {
  return invoke<{ modified: boolean }>(
    "get_tactics_blueprint_status",
    playStyle === undefined ? undefined : { playStyle },
  );
}

export async function setTacticsPhase(
  patch: Partial<TacticsPhaseSettings>,
): Promise<GameStateData> {
  return invokeForCareer<GameStateData>("set_tactics_phase", {
    buildUpStyle: patch.build_up_style,
    width: patch.width,
    tempo: patch.tempo,
    defensiveLine: patch.defensive_line,
    pressingIntensity: patch.pressing_intensity,
    defensiveShape: patch.defensive_shape,
    markingStyle: patch.marking_style,
    counterPressDuration: patch.counter_press_duration,
    breakSpeed: patch.break_speed,
  });
}
