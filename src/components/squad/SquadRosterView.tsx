import type { ContractRiskLevel } from "../../lib/contractUtils";
import { useContractRiskLevels } from "../../hooks/useContractWarningStages";
import { gameKnowledgeRevision } from "../../lib/playerKnowledge";
import { useMemo, useState } from "react";
import type {
  GameStateData,
  PlayerData,
  PlayerSelectionOptions,
  TeamData,
} from "../../store/gameStore";
import { Card } from "../ui";
import { getPlayerOvr } from "../../lib/helpers";
import type { PlayerAttribute } from "../../lib/playerAttributes";
import {
  isFirstTeamSquadPlayer,
  isMatchDayEligible,
  isRuledOutOfMatchDay,
} from "../../lib/playerSquad";
import { useTranslation } from "react-i18next";
import type { ContextMenuItem } from "../ContextMenu";
import { clearContractExitIntent, setContractExitIntent } from "../../services/contractService";
import { setStartingXi } from "../../services/squadService";
import { resolveBackendError } from "../../utils/backendI18n";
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
import { useSquadMatches } from "./useSquadMatches";
import { useFamiliarity } from "../../hooks/useFamiliarity";
import { usePositionTable } from "../../hooks/usePositionGroups";
import { useClubLineup } from "../../hooks/useTacticsLineupProjection";
import { squadRowMenuItems } from "./SquadRosterView.menu";
import {
  DEFAULT_SQUAD_LIST_SORT_STATE,
  nextSquadSort,
  sortByShownColumns,
  type SquadListSortKey,
  type SquadListSortState,
  type SquadRosterFilterControl,
  useSquadRosterFilters,
} from "./SquadRosterView.state";
import { SquadCoverage } from "./SquadRosterView.coverage";
import { SquadFilterBar } from "./SquadRosterView.filters";
import { SquadRosterTable } from "./SquadRosterTable";
import { useSquadColumns } from "./useSquadColumns";
import { useListView } from "../../hooks/useListView";
import type { DeployedPosition } from "./SquadCardGrid";
import SquadCardsView from "./SquadCardsView";
import { sortSquadRoster } from "./SquadRosterView.sort";
import type { SquadSortControlProps } from "./SquadSortControl";

export interface SquadRosterListProps extends SquadSortControlProps {
  /** The roster as filtered and sorted for the table: the cards draw the same list. */
  players: readonly PlayerData[];
  teamName: string;
  isStarter: (player: PlayerData) => boolean;
  deployedPositionOf: (player: PlayerData) => DeployedPosition | null;
  riskLevelOf: (playerId: string) => ContractRiskLevel;
  menuItemsFor: (player: PlayerData) => ContextMenuItem[];
  onSelectPlayer: (id: string) => void;
}

interface SquadRosterViewProps {
  /** The game the club's lineup is asked for: the one every screen derives its revision from. */
  gameState: GameStateData | null | undefined;
  players: PlayerData[];
  /** The squad's eligibility is the backend's for the current revision, not the previous one's. */
  squadAnswered: boolean;
  team: TeamData;
  clockDate: string;
  onSelectPlayer: (id: string, options?: PlayerSelectionOptions) => void;
  onMutationComplete?: (g: GameStateData) => void;
  sortState?: SquadListSortState;
  onSortStateChange?: (sortState: SquadListSortState) => void;
  filterControl?: SquadRosterFilterControl;
}

export default function SquadRosterView({
  gameState,
  players,
  squadAnswered,
  team,
  clockDate,
  onSelectPlayer,
  onMutationComplete,
  sortState,
  onSortStateChange,
  filterControl,
}: SquadRosterViewProps) {
  const { t, i18n } = useTranslation();
  const [view, setView] = useListView();
  const [attributeColumns, setAttributeColumns] = useSquadColumns();
  const filters = useSquadRosterFilters(filterControl);
  const { query, statusFilter } = filters;
  const [localSortState, setLocalSortState] = useState<SquadListSortState>(
    DEFAULT_SQUAD_LIST_SORT_STATE,
  );
  const [contractActionPlayerId, setContractActionPlayerId] = useState<string | null>(null);
  const [contractActionError, setContractActionError] = useState<string | null>(null);

  const positionTable = usePositionTable();
  const familiarity = useFamiliarity();
  // The club's slots as the backend has them (a moved slot as moved): the one lineup the dashboard,
  // the profile menu and Tactics share. Until it answers the formation's own positions stand.
  const lineupAnswer = useClubLineup(gameState);
  const backendLineup = lineupAnswer.lineup;
  // One flag for grading and for changing a lineup: the table, the familiarity and the squad's
  // answer for this revision.
  const canGradeLineup = lineupReady(positionTable, familiarity) && squadAnswered;
  // A change to the lineup is worked out from the club's slots, so it also waits for the backend's
  // lineup (grading and display may use the formation's own positions meanwhile): a moved slot would
  // otherwise be filled as if it were unmoved.
  const canChangeLineup = canGradeLineup && lineupAnswer.loaded;
  const roster = players
    .filter((player) => isFirstTeamSquadPlayer(player))
    .sort(
      (a, b) =>
        positionTable.lineRankOf(a.position) - positionTable.lineRankOf(b.position) ||
        getPlayerOvr(b) - getPlayerOvr(a),
    );

  const playersById = useMemo(() => new Map(roster.map((player) => [player.id, player])), [roster]);
  const riskLevelOf = useContractRiskLevels(roster, clockDate);

  const available = roster.filter(isMatchDayEligible);
  // The saved XI is drawn from everyone the backend has not ruled out: before get_squad answers no
  // player carries a verdict (so `available` is empty) and the XI would not be drawn at all. Only
  // display reads this pool; a lineup action keeps the strict `available`.
  const drawable = roster.filter((player) => !isRuledOutOfMatchDay(player));
  const formation = team.formation || "4-4-2";
  const startingXiIds = useMemo(
    () => startingXiIdsOf(backendLineup, formation, team.starting_xi_ids || [], drawable),
    [drawable, team.starting_xi_ids, formation, backendLineup],
  );
  const pitchSlotRows = buildPitchSlotRows(
    buildPitchRows(formation, backendLineup),
    startingXiIds,
    playersById,
  );
  const xiActivePosition = buildActivePositionMap(pitchSlotRows);
  const xiIds = useMemo(() => new Set(startingXiIds), [startingXiIds]);
  const roleCoverage = useMemo(
    () =>
      buildRoleCoverageSummary(
        drawable,
        startingXiIds,
        formation,
        positionTable,
        familiarity,
        backendLineup,
      ),
    [drawable, startingXiIds, formation, positionTable, familiarity, backendLineup],
  );
  const rolesNeedingCover = useMemo(
    () =>
      new Set(
        roleCoverage
          .filter((coverage) => coverage.status !== "covered")
          .map((coverage) => coverage.role),
      ),
    [roleCoverage],
  );
  const heldSortState = sortState ?? localSortState;
  const activeSortState = useMemo(
    () => sortByShownColumns(heldSortState, attributeColumns),
    [heldSortState, attributeColumns],
  );
  const sortKey = activeSortState.sortKey;
  const sortDir = activeSortState.sortDir;

  const updateSortState = (nextSortState: SquadListSortState) => {
    if (onSortStateChange) {
      onSortStateChange(nextSortState);
      return;
    }

    setLocalSortState(nextSortState);
  };

  const chooseColumns = (chosen: PlayerAttribute[]) => {
    setAttributeColumns(chosen);
    // A column taken away takes its sort with it, so that asking for it again does not bring it back.
    if (attributeColumns.some((shown) => !chosen.includes(shown))) {
      updateSortState(sortByShownColumns(heldSortState, chosen));
    }
  };

  const toggleSort = (key: SquadListSortKey) =>
    updateSortState(nextSquadSort(activeSortState, key));

  const isOutOfPosition = (player: PlayerData): boolean => {
    return (
      xiIds.has(player.id) &&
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
    xiIds.has(player.id)
      ? {
          position: getCurrentPosition(player, xiActivePosition),
          familiarity: getTacticalFit(player),
        }
      : null;

  // Search, position, age and rating are the backend's one players query, asked again when the
  // game or the eleven (which decides where each starter plays) changes.
  const matches = useSquadMatches(
    query,
    `${gameState ? gameKnowledgeRevision(gameState) : ""}|${gameState?.revision}|${startingXiIds.join(",")}`,
  );

  const matchesFilters = (player: PlayerData): boolean => {
    const inXI = xiIds.has(player.id);
    if (matches.ids && !matches.ids.has(player.id)) return false;

    switch (statusFilter) {
      case "xi":
        return inXI;
      case "bench":
        return !inXI;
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

  const filteredRoster = useMemo(() => {
    const list = roster.filter((player) => matchesFilters(player));

    return sortSquadRoster(
      list,
      activeSortState,
      { isStarter: (player) => xiIds.has(player.id), positionRankOf: positionTable.rankOf },
      i18n.language,
    );
  }, [
    activeSortState,
    formation,
    i18n.language,
    matches.ids,
    positionTable,
    roleCoverage,
    roster,
    startingXiIds,
    statusFilter,
    t,
    xiActivePosition,
    xiIds,
  ]);

  const starterCount = startingXiIds.filter((id) => id !== EMPTY_XI_SLOT).length;
  const benchCount = Math.max(roster.length - starterCount, 0);
  const naturalFitCount = roster.filter((player) => getTacticalFit(player) === "natural").length;
  const outOfPositionCount = roster.filter((player) => isOutOfPosition(player)).length;
  const injuredCount = roster.filter((player) => player.injury).length;
  const thinCoverageCount = roleCoverage.filter((coverage) => coverage.status !== "covered").length;

  // Every roster action that succeeds clears the last one's error: it no longer stands.
  const completeMutation = (game: GameStateData) => {
    setContractActionError(null);
    onMutationComplete?.(game);
  };

  const persistStartingXi = async (playerIds: string[]): Promise<void> => {
    // Nothing is saved from a lineup worked out before the table and the familiarity have loaded
    // or from a squad the backend has not answered for this revision (its eligibility is the
    // last one's).
    if (!canChangeLineup) return;
    const updated = await setStartingXi(playerIds);
    completeMutation(updated);
  };

  const updateContractExitIntent = async (
    playerId: string,
    shouldLetExpire: boolean,
  ): Promise<void> => {
    setContractActionPlayerId(playerId);
    setContractActionError(null);

    try {
      const result = shouldLetExpire
        ? await setContractExitIntent(playerId, "manager_squad_action")
        : await clearContractExitIntent(playerId);
      completeMutation(result.game);
    } catch (error) {
      setContractActionError(resolveBackendError(error));
    } finally {
      setContractActionPlayerId(null);
    }
  };

  const updateSquadPlanning = async (
    playerId: string,
    action: "promote" | "demote",
  ): Promise<void> => {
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

    if (!nextXiIds || nextXiIds.join(",") === startingXiIds.join(",")) {
      return;
    }

    try {
      await persistStartingXi(nextXiIds);
    } catch (error) {
      setContractActionError(resolveBackendError(error));
    }
  };

  const benchHasCover = available.some((candidate) => !xiIds.has(candidate.id));
  const menuContextFor = (player: PlayerData) => ({
    t,
    inStartingXi: xiIds.has(player.id),
    canBench: benchHasCover,
    contractRisk: riskLevelOf(player.id),
    contractActionPending: contractActionPlayerId === player.id,
    onSelectPlayer,
    onMutationComplete: completeMutation,
    lineupReady: canChangeLineup,
    updateSquadPlanning,
    updateContractExitIntent,
    onActionError: (error: unknown) => setContractActionError(resolveBackendError(error)),
  });

  const list: SquadRosterListProps = {
    players: filteredRoster,
    teamName: team.name,
    isStarter: (player) => xiIds.has(player.id),
    deployedPositionOf,
    riskLevelOf,
    menuItemsFor: (player) => squadRowMenuItems(player, menuContextFor(player)),
    onSelectPlayer,
    attributes: attributeColumns,
    sortKey,
    sortDir,
    onSort: toggleSort,
  };

  return (
    <div className="flex flex-col gap-4">
      <SquadFilterBar
        filters={filters}
        searchError={matches.error}
        canGradeLineup={canGradeLineup}
        counts={{
          starterCount,
          benchCount,
          naturalFitCount,
          thinCoverageCount,
          outOfPositionCount,
          injuredCount,
        }}
        shown={filteredRoster.length}
        view={view}
        setView={setView}
        attributeColumns={attributeColumns}
        chooseColumns={chooseColumns}
      />

      <Card>
        <SquadCoverage
          teamName={team.name}
          formation={formation}
          activePlayStyle={team.play_style || "Balanced"}
          shown={filteredRoster.length}
          total={roster.length}
          roleCoverage={canGradeLineup ? roleCoverage : null}
          thinCoverageCount={thinCoverageCount}
        />
        {view === "cards" ? (
          <SquadCardsView {...list} kit={team.colors} />
        ) : (
          <SquadRosterTable {...list} />
        )}
      </Card>

      {contractActionError ? (
        <div
          role="alert"
          className="rounded-lg border border-danger bg-danger-tint px-4 py-3 text-body text-danger"
        >
          {contractActionError}
        </div>
      ) : null}
    </div>
  );
}
