import { useEffect, useMemo, useState } from "react";

import type { GameStateData, PlayerData } from "../../store/gameStore";
import { useGameStore } from "../../store/gameStore";
import { useFetchedSquad } from "../../hooks/useFetchedSquad";
import { knownPlayers } from "../../lib/playerKnowledge";
import { useFamiliarity } from "../../hooks/useFamiliarity";
import { usePositionTable } from "../../hooks/usePositionGroups";
import { useAutoSetPieces } from "../../hooks/useAutoSetPieces";
import { useClubLineup } from "../../hooks/useTacticsLineupProjection";

import {
  buildAssignBestFitSlot,
  buildDemoteFromStartingXi,
  buildPitchRows,
  buildPromoteToStartingXi,
  lineupReady,
} from "../squad/SquadTab.helpers";
import { useLineupPitch } from "./useLineupPitch";
import { useLineupSelection } from "./useLineupSelection";
import { useLineupWrites } from "./useLineupWrites";
import {
  buildTacticsRoster,
  countOutOfPositionPlayers,
  findTacticsPresetBySetup,
  injuredStartersCover,
} from "./TacticsTab.helpers";
import { resolveEffectiveMatchRoles } from "./TacticsRoles.helpers";
import { isMatchDayEligible } from "../../lib/playerSquad";

interface UseTacticsLineupArgs {
  gameState: GameStateData | null;
  onGameUpdate: (g: GameStateData) => void;
  /** A write the backend refused: the screen tells the manager it did not save. */
  onWriteError: (error: unknown) => void;
}

function isPlayerEligibleForLineup(player: PlayerData | null | undefined): boolean {
  return Boolean(player && isMatchDayEligible(player));
}

export function useTacticsLineup({ gameState, onGameUpdate, onWriteError }: UseTacticsLineupArgs) {
  const { sessionState } = useGameStore();
  const positionTable = usePositionTable();
  const familiarity = useFamiliarity();
  const teamId = sessionState?.manager?.team_id ?? gameState?.manager?.team_id ?? null;
  const clockDate = sessionState?.clock.current_date ?? gameState?.clock.current_date ?? "";
  const [fetchedSquad, , squadAnswered] = useFetchedSquad(
    teamId,
    clockDate,
    sessionState ?? gameState,
  );
  const initialTeam = sessionState?.team ?? gameState?.teams?.find((t) => t.id === teamId) ?? null;
  const backendLineup = useClubLineup(gameState);
  // The position table, the familiarity, the squad's answer and the backend's side for this
  // revision: a lineup can be graded and changed. A change worked out from an older eleven must not
  // be saved. The writers, the notice and the count all read this one flag.
  const canGradeLineup =
    lineupReady(positionTable, familiarity) && squadAnswered && backendLineup.loaded;
  const initialPreset = initialTeam
    ? findTacticsPresetBySetup(
        initialTeam.formation || "4-4-2",
        initialTeam.play_style || "Balanced",
      )
    : null;
  const [pendingStartingXiIds, setPendingStartingXiIds] = useState<string[] | null>(null);

  const team = sessionState?.team ?? gameState?.teams?.find((t) => t.id === teamId) ?? null;
  const players = fetchedSquad ?? knownPlayers(gameState?.players ?? []);
  const roster = team ? buildTacticsRoster(players, team.id, positionTable) : [];

  const formation = team?.formation || "4-4-2";
  const activePlayStyle = team?.play_style || "Balanced";
  const savedStartingXiKey = (team?.starting_xi_ids || []).join(",");
  const playersById = useMemo(() => new Map(roster.map((player) => [player.id, player])), [roster]);
  const available = roster.filter(isMatchDayEligible);
  const pitchRows = useMemo(
    () => buildPitchRows(formation, backendLineup.lineup),
    [formation, backendLineup.lineup],
  );

  // The eleven is the one the match would field, as the backend picks it (`get_tactics_lineup`);
  // the screen keeps no selection of its own. A change the manager just made shows at once, until
  // the save's answer catches up, and the saved eleven stands in until the first answer arrives.
  const backendEleven = backendLineup.lineup?.eleven.map((slot) => slot.player_id) ?? null;
  const startingXiIds = useMemo(
    () =>
      (pendingStartingXiIds && pendingStartingXiIds.length > 0
        ? pendingStartingXiIds
        : (backendEleven ?? team?.starting_xi_ids ?? [])
      ).filter((id) => playersById.has(id)),
    [
      (pendingStartingXiIds || []).join(","),
      (backendEleven || []).join(","),
      (team?.starting_xi_ids || []).join(","),
      roster.map((player) => player.id).join(","),
    ],
  );

  const startingXI = useMemo(
    () =>
      startingXiIds
        .map((id) => playersById.get(id))
        .filter((player): player is PlayerData => player != null),
    [playersById, startingXiIds],
  );

  useEffect(() => {
    if (!pendingStartingXiIds) return;
    if (savedStartingXiKey === pendingStartingXiIds.join(",")) {
      setPendingStartingXiIds(null);
    }
  }, [pendingStartingXiIds, savedStartingXiKey]);

  const { pitchSlots, bench, xiActivePosition } = useLineupPitch({
    pitchRows,
    startingXiIds,
    playersById,
    roster,
  });

  // No count is claimed before the lineup can be graded: a "0" there would read as "all in place".
  const outOfPositionCount = canGradeLineup
    ? countOutOfPositionPlayers(startingXI, xiActivePosition, positionTable, familiarity)
    : null;
  const autoSetPieces = useAutoSetPieces(startingXiIds, sessionState ?? gameState);
  const effectiveMatchRoles = useMemo(
    () => resolveEffectiveMatchRoles(startingXI, team?.match_roles, autoSetPieces),
    [team?.match_roles, startingXI, autoSetPieces],
  );

  const writes = useLineupWrites({
    canGradeLineup,
    startingXI,
    matchRoles: team?.match_roles,
    setPendingStartingXiIds,
    onGameUpdate,
    onWriteError,
  });
  const selection = useLineupSelection({
    playersById,
    startingXiIds,
    persistStartingXI: writes.persistStartingXI,
  });

  // Not while a save is out: the eleven shown is then the manager's own, on its way to being saved.
  const injuredCover =
    canGradeLineup && !pendingStartingXiIds
      ? injuredStartersCover(team?.starting_xi_ids ?? [], startingXI, playersById)
      : null;

  /** Saves the eleven on the screen, so the saved one no longer names the injured. */
  async function handleKeepLineup(): Promise<void> {
    if (await writes.persistStartingXI(startingXiIds)) selection.clearLineupSelection();
  }

  async function handleAssignBestFit(playerId: string): Promise<void> {
    const nextXiIds = buildAssignBestFitSlot(
      startingXiIds,
      playersById,
      formation,
      playerId,
      positionTable,
      familiarity,
      backendLineup.lineup,
    );

    if (!nextXiIds || nextXiIds.join(",") === startingXiIds.join(",")) {
      return;
    }

    if (await writes.persistStartingXI(nextXiIds)) selection.clearLineupSelection();
  }

  async function handlePromoteBenchPlayer(playerId: string): Promise<void> {
    if (!isPlayerEligibleForLineup(playersById.get(playerId))) {
      return;
    }

    const nextXiIds = buildPromoteToStartingXi(
      startingXiIds,
      playersById,
      formation,
      playerId,
      positionTable,
      familiarity,
      backendLineup.lineup,
    );

    if (!nextXiIds || nextXiIds.join(",") === startingXiIds.join(",")) {
      return;
    }

    if (await writes.persistStartingXI(nextXiIds)) selection.clearLineupSelection();
  }

  async function handleDemoteStarter(playerId: string): Promise<void> {
    const nextXiIds = buildDemoteFromStartingXi(
      startingXiIds,
      available,
      formation,
      playerId,
      positionTable,
      familiarity,
      backendLineup.lineup,
    );

    if (!nextXiIds || nextXiIds.join(",") === startingXiIds.join(",")) {
      return;
    }

    if (await writes.persistStartingXI(nextXiIds)) selection.clearLineupSelection();
  }

  return {
    /** Lineup changes are possible: the writers, the notice and the count read this one flag. */
    lineupReady: canGradeLineup,
    /** The one familiarity table the screen grades with (its count, its writers, its pitch). */
    familiarity,
    lineup: backendLineup.lineup, // the backend's side: the table's per-slot words and groups
    team,
    formation,
    activePlayStyle,
    initialPreset,
    roster,
    startingXI,
    bench,
    xiActivePosition,
    pitchSlots,
    outOfPositionCount,
    effectiveMatchRoles,
    autoSetPieces,
    selectedPlayer: selection.selectedPlayer,
    comparePlayer: selection.comparePlayer,
    selectedPlayerId: selection.selectedPlayerId,
    comparePlayerId: selection.comparePlayerId,
    canConfirmSwap: selection.canConfirmSwap,
    swapBlockedReason: selection.swapBlockedReason,
    handleFormationChange: writes.handleFormationChange,
    handleSlotPositionChange: writes.handleSlotPositionChange,
    handlePlayStyleChange: writes.handlePlayStyleChange,
    handleApplyTacticPreset: writes.handleApplyTacticPreset,
    injuredCover,
    handleKeepLineup,
    handleAssignBestFit,
    handlePromoteBenchPlayer,
    handleDemoteStarter,
    clearLineupSelection: selection.clearLineupSelection,
    handleLineupPlayerClick: selection.handleLineupPlayerClick,
    handleConfirmSwap: selection.handleConfirmSwap,
    handleAssignMatchRole: writes.handleAssignMatchRole,
    handleTacticsPhaseChange: writes.handleTacticsPhaseChange,
  };
}
