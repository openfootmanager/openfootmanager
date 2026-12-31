import { useFamiliarity } from "../../hooks/useFamiliarity";
import { usePositionTable } from "../../hooks/usePositionGroups";
import { useClubLineup } from "../../hooks/useTacticsLineupProjection";
import { getPlayerOvr } from "../../lib/helpers";
import {
  isFirstTeamSquadPlayer,
  isMatchDayEligible,
  isRuledOutOfMatchDay,
} from "../../lib/playerSquad";
import type { GameStateData, PlayerData, TeamData } from "../../store/gameStore";
import type { DeployedPosition } from "./SquadCardGrid";
import type { FilterScope } from "./SquadRosterView.state";
import {
  buildActivePositionMap,
  buildRoleCoverageSummary,
  buildDemoteFromStartingXi,
  EMPTY_XI_SLOT,
  getBestRoleForFormation,
  getCurrentPosition,
  buildPitchRows,
  buildPitchSlotRows,
  buildPromoteToStartingXi,
  getSquadTacticalFit,
  lineupReady,
  isPlayerOutOfPosition,
  startingXiIdsOf,
} from "./SquadTab.helpers";

export function useSquadRosterLineup(
  gameState: GameStateData | null | undefined,
  team: Pick<TeamData, "formation" | "starting_xi_ids">,
  players: readonly PlayerData[],
  squadAnswered: boolean,
) {
  const positionTable = usePositionTable();
  const familiarity = useFamiliarity();
  const lineupAnswer = useClubLineup(gameState);
  const backendLineup = lineupAnswer.lineup;
  const canGradeLineup = lineupReady(positionTable, familiarity) && squadAnswered;
  // Grading can use the formation while loading. Writes must wait for any slots the manager moved.
  const canChangeLineup = canGradeLineup && lineupAnswer.loaded;
  const roster = players
    .filter((player) => isFirstTeamSquadPlayer(player))
    .sort(
      (a, b) =>
        positionTable.lineRankOf(a.position) - positionTable.lineRankOf(b.position) ||
        getPlayerOvr(b) - getPlayerOvr(a),
    );

  const playersById = new Map(roster.map((player) => [player.id, player]));

  const available = roster.filter(isMatchDayEligible);
  // The saved XI is drawn from everyone the backend has not ruled out: before get_squad answers no
  // player carries a verdict (so `available` is empty) and the XI would not be drawn at all. Only
  // display reads this pool; a lineup action keeps the strict `available`.
  const drawable = roster.filter((player) => !isRuledOutOfMatchDay(player));
  const formation = team.formation || "4-4-2";
  const startingXiIds = startingXiIdsOf(
    backendLineup,
    formation,
    team.starting_xi_ids || [],
    drawable,
  );
  const pitchSlotRows = buildPitchSlotRows(
    buildPitchRows(formation, backendLineup),
    startingXiIds,
    playersById,
  );
  const xiActivePosition = buildActivePositionMap(pitchSlotRows);
  const xiIds = new Set(startingXiIds);
  const isStarter = (player: PlayerData) => xiIds.has(player.id);
  const roleCoverage = buildRoleCoverageSummary(
    drawable,
    startingXiIds,
    formation,
    positionTable,
    familiarity,
    backendLineup,
  );
  const thinCoverage = roleCoverage.filter((coverage) => coverage.status !== "covered");
  const rolesNeedingCover = new Set(thinCoverage.map((coverage) => coverage.role));

  const isOutOfPosition = (player: PlayerData): boolean => {
    return (
      isStarter(player) &&
      isPlayerOutOfPosition(
        player,
        getCurrentPosition(player, xiActivePosition),
        positionTable,
        familiarity,
      )
    );
  };

  const getTacticalFit = (player: PlayerData) => {
    return getSquadTacticalFit(
      player,
      getCurrentPosition(player, xiActivePosition),
      positionTable,
      familiarity,
    );
  };

  /** A starter's slot and how it suits him, as his row's badge and his card both say it. */
  const deployedPositionOf = (player: PlayerData): DeployedPosition | null =>
    isStarter(player)
      ? {
          position: getCurrentPosition(player, xiActivePosition),
          familiarity: getTacticalFit(player),
        }
      : null;

  const matchesStatus = (player: PlayerData, status: FilterScope): boolean => {
    switch (status) {
      case "xi":
        return isStarter(player);
      case "bench":
        return !isStarter(player);
      case "naturalFit":
        return getTacticalFit(player) === "natural";
      case "needsCover":
        return rolesNeedingCover.has(
          getBestRoleForFormation(player, formation, positionTable, backendLineup),
        );
      case "outOfPosition":
        return isOutOfPosition(player);
      case "injured":
        return Boolean(player.injury);
      default:
        return true;
    }
  };

  const planLineupChange = (playerId: string, action: "promote" | "demote") => {
    const nextXiIds =
      action === "promote"
        ? buildPromoteToStartingXi(
            startingXiIds,
            playersById,
            formation,
            playerId,
            positionTable,
            familiarity,
            backendLineup,
          )
        : buildDemoteFromStartingXi(
            startingXiIds,
            available,
            formation,
            playerId,
            positionTable,
            familiarity,
            backendLineup,
          );

    return nextXiIds && nextXiIds.join(",") !== startingXiIds.join(",") ? nextXiIds : null;
  };

  const starterCount = startingXiIds.filter((id) => id !== EMPTY_XI_SLOT).length;
  return {
    roster,
    formation,
    startingXiIds,
    roleCoverage,
    canGradeLineup,
    canChangeLineup,
    benchHasCover: available.some((player) => !isStarter(player)),
    planLineupChange,
    deployedPositionOf,
    isStarter,
    positionRankOf: positionTable.rankOf,
    matchesStatus,
    counts: {
      starterCount,
      benchCount: Math.max(roster.length - starterCount, 0),
      naturalFitCount: roster.filter((player) => getTacticalFit(player) === "natural").length,
      outOfPositionCount: roster.filter(isOutOfPosition).length,
      injuredCount: roster.filter((player) => player.injury).length,
      thinCoverageCount: thinCoverage.length,
    },
  };
}
