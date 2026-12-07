import { getPlayerOvr } from "../../lib/helpers";
import { isFirstTeamSquadPlayer } from "../../lib/playerSquad";
import type { FamiliarityTable } from "../../hooks/useFamiliarity";
import type { PositionTable } from "../../lib/positionTable";
import type { PlayerData } from "../../store/gameStore";
import type { TacticsLineup } from "../../store/generated/TacticsLineup";
import type { PitchSpot } from "../../store/generated/PitchSpot";
import type { PlayerRole } from "../../store/types";
import { type PitchSlotRow, isPlayerOutOfPosition } from "../squad/SquadTab.helpers";
import { pointOfSpot } from "./TacticsPitch.helpers";
export { FORMATIONS } from "../match/types";

export interface TacticsPresetDefinition {
  descriptionKey: string;
  formation: string;
  id: string;
  playStyle: string;
}

export interface TacticsPitchSlot {
  index: number;
  player: PlayerData | null;
  position: string;
  rowLabel: string;
  x: number;
  y: number;
  /** Where the manager stood the slot, when he moved it from where the formation draws it. */
  spot: PitchSpot | null;
}

export const TACTICS_PRESETS: TacticsPresetDefinition[] = [
  {
    id: "balanced-control",
    formation: "4-4-2",
    playStyle: "Balanced",
    descriptionKey: "tactics.presetDescriptions.balanced-control",
  },
  {
    id: "wing-play",
    formation: "4-3-3",
    playStyle: "Attacking",
    descriptionKey: "tactics.presetDescriptions.wing-play",
  },
  {
    id: "high-press",
    formation: "3-4-3",
    playStyle: "HighPress",
    descriptionKey: "tactics.presetDescriptions.high-press",
  },
  {
    id: "counter-attack",
    formation: "4-2-3-1",
    playStyle: "Counter",
    descriptionKey: "tactics.presetDescriptions.counter-attack",
  },
  {
    id: "low-block",
    formation: "5-3-2",
    playStyle: "Defensive",
    descriptionKey: "tactics.presetDescriptions.low-block",
  },
];

export function buildTacticsRoster(
  players: PlayerData[],
  teamId: string,
  positionTable: PositionTable,
): PlayerData[] {
  return players
    .filter((player) => player.team_id === teamId && isFirstTeamSquadPlayer(player))
    .sort((leftPlayer, rightPlayer) => {
      return (
        positionTable.lineRankOf(leftPlayer.position) -
          positionTable.lineRankOf(rightPlayer.position) ||
        getPlayerOvr(rightPlayer) - getPlayerOvr(leftPlayer)
      );
    });
}

export function countOutOfPositionPlayers(
  startingPlayers: PlayerData[],
  xiActivePosition: Map<string, string>,
  positionTable: PositionTable,
  familiarity?: FamiliarityTable,
): number {
  return startingPlayers.filter((player) => {
    const currentPosition = xiActivePosition.get(player.id) ?? player.position;

    return isPlayerOutOfPosition(player, currentPosition, positionTable, familiarity);
  }).length;
}

export function getSelectedAndComparePlayers(
  comparePlayerId: string | null,
  playersById: Map<string, PlayerData>,
  selectedPlayerId: string | null,
): {
  comparePlayer: PlayerData | null;
  selectedPlayer: PlayerData | null;
} {
  const selectedPlayer = selectedPlayerId ? (playersById.get(selectedPlayerId) ?? null) : null;

  const comparePlayer =
    selectedPlayerId && comparePlayerId && selectedPlayerId !== comparePlayerId
      ? (playersById.get(comparePlayerId) ?? null)
      : null;

  return {
    comparePlayer,
    selectedPlayer,
  };
}

function parseCoordinateValue(value: string): number {
  const parsed = Number.parseFloat(value);
  return Number.isFinite(parsed) ? parsed : 50;
}

function getSlotXCoordinates(slotCount: number): number[] {
  // Rows of five (back/mid fives in 4-5-1, 3-5-2, 5-4-1…) get pushed toward
  // the touchlines so neighbouring markers don't overlap; smaller rows keep
  // the centered even spread.
  if (slotCount >= 5) {
    return Array.from(
      { length: slotCount },
      (_, index) => Math.round((10 + (index * 80) / (slotCount - 1)) * 10) / 10,
    );
  }

  return Array.from(
    { length: slotCount },
    (_, index) => Math.round(((index + 1) / (slotCount + 1)) * 100 * 10) / 10,
  );
}

/**
 * The pitch's slots, each where it is drawn: in its row, spread across it, or at the spot the
 * manager stood it (`spots`, one entry per slot of the formation by its index).
 */
export function buildTacticsPitchSlots(
  rows: PitchSlotRow[],
  spots?: ReadonlyArray<PitchSpot | null> | null,
): TacticsPitchSlot[] {
  return rows.flatMap((row) => {
    const rowY = parseCoordinateValue(row.y);
    const rowXCoordinates = getSlotXCoordinates(row.slots.length);

    return row.slots.map((slot, slotIndex) => {
      const spot = spots?.[slot.index] ?? null;
      const drawn = spot ? pointOfSpot(spot) : { x: rowXCoordinates[slotIndex] ?? 50, y: rowY };
      return {
        index: slot.index,
        player: slot.player,
        position: slot.position,
        rowLabel: row.label,
        x: drawn.x,
        y: drawn.y,
        spot,
      };
    });
  });
}

export function findTacticsPresetBySetup(
  formation: string,
  playStyle: string,
): TacticsPresetDefinition | null {
  return (
    TACTICS_PRESETS.find(
      (preset) => preset.formation === formation && preset.playStyle === playStyle,
    ) ?? null
  );
}

/**
 * The role each starter plays, as the match will play it: the backend's lineup names it slot by slot
 * (the role he was given if his slot admits it, else the standard one), and it wins over the role
 * stored on the player, which a move to another slot can leave stale (a striker's poacher moved to
 * left-back). The table and the pitch both show this, so they cannot disagree.
 */
export function effectivePlayerRoles(
  lineup: TacticsLineup | null,
  playerRoles: Record<string, PlayerRole> | undefined,
): Record<string, PlayerRole> | undefined {
  if (!lineup) return playerRoles;
  const roles: Record<string, PlayerRole> = { ...playerRoles };
  for (const slot of lineup.eleven) roles[slot.player_id] = slot.role;
  return roles;
}

/**
 * The formation and play style a team plays, as one comparable string: what a preset's write
 * changes, and what the screen compares to know the setup changed under a choice.
 */
export function setupKey(formation: string, playStyle: string): string {
  return `${formation}|${playStyle}`;
}
