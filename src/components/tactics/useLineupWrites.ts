import type { GameStateData, PlayerData, TeamMatchRolesData } from "../../store/gameStore";
import {
  applyTacticPreset,
  setFormation,
  setPlayStyle,
  setSlotPosition,
  setSlotSpot,
  setStartingXi,
  setTacticsPhase as setTacticsPhaseService,
  setTeamMatchRoles,
} from "../../services/squadService";
import type { PitchSpot } from "../../store/generated/PitchSpot";
import type { TacticsPhaseSettings } from "../../store/types";
import { buildUpdatedMatchRolesForAssignment } from "./TacticsRoles.helpers";

interface UseLineupWritesArgs {
  /** A lineup worked out before the position table and familiarity loaded is not saved. */
  canGradeLineup: boolean;
  startingXI: PlayerData[];
  matchRoles: TeamMatchRolesData | undefined;
  /** The optimistic eleven shown while the backend answers. */
  setPendingStartingXiIds: (playerIds: string[] | null) => void;
  onGameUpdate: (state: GameStateData) => void;
  /** A write the backend refused: the screen tells the manager it did not save. */
  onWriteError: (error: unknown) => void;
}

/**
 * Every backend write the tactics lineup makes: the eleven, formation, play style, preset, match
 * roles and phase settings. Split out of `useTacticsLineup` so the data and selection hooks stay
 * read-only (#1426).
 */
export function useLineupWrites({
  canGradeLineup,
  startingXI,
  matchRoles,
  setPendingStartingXiIds,
  onGameUpdate,
  onWriteError,
}: UseLineupWritesArgs) {
  /** Whether the lineup was saved: a selection is kept when it was not (nothing changed). */
  async function persistStartingXI(playerIds: string[]): Promise<boolean> {
    if (!canGradeLineup) return false;
    setPendingStartingXiIds(playerIds);
    try {
      const updated = await setStartingXi(playerIds);
      onGameUpdate(updated);
      return true;
    } catch (error) {
      setPendingStartingXiIds(null);
      console.error("Failed to set starting XI:", error);
      onWriteError(error);
      return false;
    }
  }

  async function handleFormationChange(nextFormation: string): Promise<boolean> {
    try {
      const updated = await setFormation(nextFormation);
      onGameUpdate(updated);
      return true;
    } catch (error) {
      console.error("Failed to set formation:", error);
      onWriteError(error);
      return false;
    }
  }

  /** A slot moved to another position of its line: one write, a refusal shown, not only logged. */
  async function handleSlotPositionChange(slotIndex: number, position: string): Promise<boolean> {
    try {
      const updated = await setSlotPosition(slotIndex, position);
      onGameUpdate(updated);
      return true;
    } catch (error) {
      console.error("Failed to set slot position:", error);
      onWriteError(error);
      return false;
    }
  }

  /**
   * A slot stood at a spot on the pitch, or put back where the formation draws it (`null`): one
   * write, a refusal shown, not only logged.
   */
  async function handleSlotSpotChange(slotIndex: number, spot: PitchSpot | null): Promise<boolean> {
    try {
      const updated = await setSlotSpot(slotIndex, spot);
      onGameUpdate(updated);
      return true;
    } catch (error) {
      console.error("Failed to set slot spot:", error);
      onWriteError(error);
      return false;
    }
  }

  async function handlePlayStyleChange(playStyle: string): Promise<boolean> {
    try {
      const updated = await setPlayStyle(playStyle);
      onGameUpdate(updated);
      return true;
    } catch (error) {
      console.error("Failed to set play style:", error);
      onWriteError(error);
      return false;
    }
  }

  async function handleApplyTacticPreset(
    nextFormation: string,
    playStyle: string,
    options: { keepInstructions?: boolean } = {},
  ): Promise<boolean> {
    try {
      const updated = await applyTacticPreset(nextFormation, playStyle, options.keepInstructions);
      onGameUpdate(updated);
      return true;
    } catch (error) {
      console.error("Failed to apply tactic preset:", error);
      onWriteError(error);
      return false;
    }
  }

  async function persistMatchRoles(nextRoles: TeamMatchRolesData): Promise<void> {
    try {
      const updated = await setTeamMatchRoles(nextRoles);
      onGameUpdate(updated);
    } catch (error) {
      console.error("Failed to set team match roles:", error);
      onWriteError(error);
    }
  }

  async function handleAssignMatchRole(
    role: keyof TeamMatchRolesData,
    playerId: string,
  ): Promise<void> {
    await persistMatchRoles(
      buildUpdatedMatchRolesForAssignment(startingXI, matchRoles, role, playerId),
    );
  }

  async function handleTacticsPhaseChange(patch: Partial<TacticsPhaseSettings>): Promise<void> {
    try {
      const updated = await setTacticsPhaseService(patch);
      onGameUpdate(updated);
    } catch (error) {
      console.error("Failed to set tactics phase:", error);
      onWriteError(error);
    }
  }

  return {
    persistStartingXI,
    handleFormationChange,
    handleSlotPositionChange,
    handleSlotSpotChange,
    handlePlayStyleChange,
    handleApplyTacticPreset,
    handleAssignMatchRole,
    handleTacticsPhaseChange,
  };
}
