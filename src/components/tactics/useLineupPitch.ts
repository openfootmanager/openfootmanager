import { useMemo } from "react";

import type { PlayerData } from "../../store/gameStore";
import type { PitchSpot } from "../../store/generated/PitchSpot";
import {
  buildActivePositionMap,
  buildPitchSlotRows,
  type PitchRow,
  type PitchSlotRow,
} from "../squad/SquadTab.helpers";
import { buildTacticsPitchSlots } from "./TacticsTab.helpers";

interface UseLineupPitchArgs {
  pitchRows: PitchRow[];
  startingXiIds: string[];
  playersById: Map<string, PlayerData>;
  roster: PlayerData[];
  /** Where the manager stood each slot, by slot index; none for a club that placed nobody. */
  slotSpots?: ReadonlyArray<PitchSpot | null> | null;
}

/**
 * The pitch and bench derived from the eleven, and the deployed position of each starter. Split
 * out of `useTacticsLineup` so the main hook composes data, selection and writes instead of
 * carrying every projection itself (#1426).
 */
export function useLineupPitch({
  pitchRows,
  startingXiIds,
  playersById,
  roster,
  slotSpots,
}: UseLineupPitchArgs) {
  const pitchSlotRows = useMemo<PitchSlotRow[]>(
    () => buildPitchSlotRows(pitchRows, startingXiIds, playersById),
    [pitchRows, playersById, startingXiIds],
  );
  const pitchSlots = useMemo(
    () => buildTacticsPitchSlots(pitchSlotRows, slotSpots),
    [pitchSlotRows, slotSpots],
  );
  const xiIds = new Set(startingXiIds);
  const bench = roster.filter((player) => !xiIds.has(player.id));
  const xiActivePosition = useMemo(() => buildActivePositionMap(pitchSlotRows), [pitchSlotRows]);

  return { pitchSlotRows, pitchSlots, bench, xiActivePosition };
}
