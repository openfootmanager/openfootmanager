import type { JSX } from "react";

import type { PlayerSelectionOptions } from "../../store/gameStore";
import type { PitchSpot } from "../../store/generated/PitchSpot";
import type { PlayerRole } from "../../store/types";
import TacticsLineupFrame from "./TacticsLineupFrame";
import TacticsPitch from "./TacticsPitch";
import TacticsPlayerTable from "./TacticsPlayerTable";
import type { useTacticsLineup } from "./useTacticsLineup";

/** Each slot's position by its index, whatever order the pitch draws them in. */
function slotPositionsByIndex(slots: readonly { index: number; position: string }[]): string[] {
  const positions: string[] = [];
  for (const slot of slots) positions[slot.index] = slot.position;
  return positions;
}

/** What the lineup region reads and drives of the Tactics tab's lineup state. */
export type TacticsLineupState = Pick<
  ReturnType<typeof useTacticsLineup>,
  | "startingXI"
  | "bench"
  | "pitchSlots"
  | "lineup"
  | "team"
  | "formation"
  | "familiarity"
  | "lineupReady"
  | "selectedPlayerId"
  | "comparePlayerId"
  | "effectiveMatchRoles"
  | "outOfPositionCount"
  | "clearLineupSelection"
  | "handleAssignBestFit"
  | "handleAssignMatchRole"
  | "handleDemoteStarter"
  | "handleLineupPlayerClick"
  | "handlePromoteBenchPlayer"
>;

interface TacticsLineupSectionProps {
  state: TacticsLineupState;
  /** The roles shown in the table: the match's own, not a stale stored one. */
  playerRoles: Record<string, PlayerRole> | undefined;
  /** A role chosen in the table: one write, whose refusal the tab shows. */
  onRoleChange: (playerId: string, role: PlayerRole) => void;
  onSlotPositionChange: (slotIndex: number, position: string) => void;
  /** A slot stood on the pitch, or put back (`null`): resolves false when it was not saved. */
  onSlotSpotChange: (slotIndex: number, spot: PitchSpot | null) => Promise<boolean>;
  onSelectPlayer: (id: string, options?: PlayerSelectionOptions) => void;
}

/**
 * The lineup region of the Tactics tab, inside its frame: the player table, where the eleven, the
 * roles and the slots' positions are changed, and the pitch, which shows the eleven and is where a
 * player is stood somewhere of the manager's own. Their callbacks turn their events into the lineup
 * state's operations.
 */
export default function TacticsLineupSection({
  state,
  playerRoles,
  onRoleChange,
  onSlotPositionChange,
  onSlotSpotChange,
  onSelectPlayer,
}: TacticsLineupSectionProps): JSX.Element {
  const {
    startingXI,
    bench,
    pitchSlots,
    lineup,
    team,
    formation,
    familiarity,
    lineupReady,
    selectedPlayerId,
    comparePlayerId,
    effectiveMatchRoles,
    outOfPositionCount,
    clearLineupSelection,
    handleAssignBestFit,
    handleAssignMatchRole,
    handleDemoteStarter,
    handleLineupPlayerClick,
    handlePromoteBenchPlayer,
  } = state;

  return (
    <TacticsLineupFrame
      table={
        <TacticsPlayerTable
          starters={startingXI}
          others={bench}
          slotPositions={slotPositionsByIndex(pitchSlots)}
          lineup={lineup}
          playerRoles={playerRoles}
          matchRoles={effectiveMatchRoles}
          selectedPlayerId={selectedPlayerId}
          comparePlayerId={comparePlayerId}
          onTacticalSelect={(playerId, section) => {
            void handleLineupPlayerClick(playerId, section);
          }}
          onRoleChange={onRoleChange}
          onSlotPositionChange={onSlotPositionChange}
          onOpenPlayerProfile={onSelectPlayer}
          onAssignMatchRole={(role, playerId) => {
            void handleAssignMatchRole(role, playerId);
          }}
          onPromoteBench={(playerId) => {
            void handlePromoteBenchPlayer(playerId);
          }}
          onDemoteStarter={(playerId) => {
            void handleDemoteStarter(playerId);
          }}
          onAssignBestFit={(playerId) => {
            void handleAssignBestFit(playerId);
          }}
          onClearSelection={clearLineupSelection}
        />
      }
      pitch={
        <TacticsPitch
          familiarity={familiarity}
          lineupReady={lineupReady}
          formation={formation}
          comparePlayerId={comparePlayerId}
          matchRoles={effectiveMatchRoles}
          tacticsPhase={team?.tactics_phase}
          outOfPositionCount={outOfPositionCount}
          pitchSlots={pitchSlots}
          placements={lineup?.slot_placements}
          onPlaceSlot={onSlotSpotChange}
          selectedPlayerId={selectedPlayerId}
        />
      }
    />
  );
}
