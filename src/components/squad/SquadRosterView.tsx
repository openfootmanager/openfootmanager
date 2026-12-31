import type { ContractRiskLevel } from "../../lib/contractUtils";
import { useContractRiskLevels } from "../../hooks/useContractWarningStages";
import { gameKnowledgeRevision } from "../../lib/playerKnowledge";
import PlayerListFilters from "../players/PlayerListFilters";
import { useMemo, useState } from "react";
import type {
  GameStateData,
  PlayerData,
  PlayerSelectionOptions,
  TeamData,
} from "../../store/gameStore";
import { Badge, Card, Select, ViewSwitch } from "../ui";
import { Users } from "lucide-react";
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
  translatePositionAbbreviation,
} from "./SquadTab.helpers";
import { squadPageQuery, useSquadMatches } from "./useSquadMatches";
import { useFamiliarity } from "../../hooks/useFamiliarity";
import { usePositionTable } from "../../hooks/usePositionGroups";
import { useClubLineup } from "../../hooks/useTacticsLineupProjection";
import { findTacticsPresetBySetup } from "../tactics/TacticsTab.helpers";
import { squadRowMenuItems } from "./SquadRosterView.menu";
import {
  DEFAULT_SQUAD_LIST_SORT_STATE,
  isSquadQueryActive,
  nextSquadSort,
  sortByShownColumns,
  SQUAD_FIT_STATUS_OPTIONS,
  type FilterScope,
  type SquadListSortKey,
  type SquadListSortState,
  type SquadRosterFilterControl,
  useSquadRosterFilters,
} from "./SquadRosterView.state";
import { SquadColumnsButton } from "./SquadColumnsButton";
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
  const { query, statusFilter, patchQuery, setStatusFilter, clearFilters } =
    useSquadRosterFilters(filterControl);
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
  const activePlayStyle = team.play_style || "Balanced";
  const currentPreset = findTacticsPresetBySetup(formation, activePlayStyle);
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

  const hasActiveFilters = isSquadQueryActive(query) || statusFilter !== "all";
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
      <Card>
        <div className="p-4 flex flex-wrap items-start gap-3">
          <div className="min-w-0 flex-1">
            <PlayerListFilters
              query={squadPageQuery(query)}
              onChange={patchQuery}
              statusOptions={[]}
              trailing={
                <>
                  <Select
                    value={statusFilter}
                    onChange={(event) => setStatusFilter(event.target.value as FilterScope)}
                    aria-label={t("common.status")}
                  >
                    <option value="all">{t("common.allPlayers")}</option>
                    <option value="xi">{t("preMatch.startingXI")}</option>
                    <option value="bench">{t("preMatch.substitutes")}</option>
                    {/* Keep a retained fit choice visible while grading is unavailable. */}
                    {SQUAD_FIT_STATUS_OPTIONS.filter(
                      ([value]) => canGradeLineup || value === statusFilter,
                    ).map(([value, label]) => (
                      <option key={value} value={value} disabled={!canGradeLineup}>
                        {t(label)}
                      </option>
                    ))}
                    <option value="injured">{t("common.injured")}</option>
                  </Select>
                  <button
                    type="button"
                    onClick={clearFilters}
                    disabled={!hasActiveFilters}
                    className={`px-3 py-2 rounded-lg text-xs font-heading font-bold uppercase tracking-wider transition-all focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-focus ${
                      hasActiveFilters
                        ? "bg-sunken text-fg-muted hover:bg-hover hover:text-fg"
                        : "bg-sunken text-fg-subtle cursor-not-allowed"
                    }`}
                  >
                    {t("common.clear")}
                  </button>
                </>
              }
            />
            {matches.error ? (
              <p role="alert" className="text-caption text-danger">
                {matches.error}
              </p>
            ) : null}
          </div>
          <div className="flex items-center gap-3">
            {view === "table" ? (
              <SquadColumnsButton chosen={attributeColumns} onChange={chooseColumns} />
            ) : null}
            <ViewSwitch value={view} onChange={setView} />
          </div>
        </div>
        <div className="px-4 pb-4 flex flex-wrap gap-2">
          <Badge variant="primary" size="sm">
            {starterCount} {t("squad.starter")}
          </Badge>
          <Badge variant="neutral" size="sm">
            {benchCount} {t("squad.benchOption")}
          </Badge>
          {canGradeLineup ? (
            <Badge variant="success" size="sm">
              {naturalFitCount} {t("squad.naturalFit")}
            </Badge>
          ) : null}
          {/* Coverage counts natural starters by the backend's grade: nothing is claimed before it. */}
          {canGradeLineup ? (
            <Badge variant={thinCoverageCount > 0 ? "accent" : "success"} size="sm">
              {thinCoverageCount} {t("squad.needsCover")}
            </Badge>
          ) : null}
          {canGradeLineup ? (
            <Badge variant={outOfPositionCount > 0 ? "danger" : "success"} size="sm">
              {outOfPositionCount} {t("squad.outOfPosition")}
            </Badge>
          ) : null}
          <Badge variant={injuredCount > 0 ? "danger" : "neutral"} size="sm">
            {injuredCount} {t("common.injured")}
          </Badge>
          <Badge variant="primary" size="sm">
            {filteredRoster.length} {t("squad.playersLabel")}
          </Badge>
        </div>
        {/* Why the lineup actions are disabled, so they are not silent. */}
        {canGradeLineup ? null : (
          <p role="status" className="px-4 pb-4 text-caption text-fg-muted">
            {t("common.lineupLoading")}
          </p>
        )}
      </Card>

      <Card>
        <div className="p-4 border-b border-gray-100 dark:border-navy-600 bg-linear-to-r from-navy-700 to-navy-800 rounded-t-xl">
          <h3 className="text-sm font-heading font-bold text-white uppercase tracking-wide flex items-center gap-2">
            <Users className="w-4 h-4 text-accent-400" />
            {t("squad.title", { team: team.name })}
          </h3>
          <p className="text-xs text-gray-400 mt-0.5">
            {filteredRoster.length} / {roster.length} {t("squad.playersLabel")}
          </p>
          <p className="text-xs text-gray-400 mt-1">
            {t("squad.currentPlan")}: {formation} /{" "}
            {currentPreset
              ? t(`tactics.presetNames.${currentPreset.id}`, currentPreset.id)
              : t(`common.playStyles.${activePlayStyle}`, activePlayStyle)}
          </p>
          {canGradeLineup ? (
            <div className="mt-3 flex flex-col gap-2">
              <div className="flex flex-wrap items-center gap-2">
                <span className="text-xs font-heading font-bold uppercase tracking-wider text-gray-300">
                  {t("squad.coverageTitle")}
                </span>
                <Badge variant={thinCoverageCount > 0 ? "danger" : "success"} size="sm">
                  {thinCoverageCount > 0
                    ? t("squad.coverageNeedsAttention", {
                        count: thinCoverageCount,
                      })
                    : t("squad.coverageStable")}
                </Badge>
              </div>
              <div className="flex flex-wrap gap-2">
                {roleCoverage.map((coverage) => (
                  <Badge
                    key={coverage.role}
                    variant={
                      coverage.status === "covered"
                        ? "success"
                        : coverage.status === "thin"
                          ? "accent"
                          : "danger"
                    }
                    size="sm"
                    className="gap-1"
                  >
                    <span>{translatePositionAbbreviation(t, coverage.role)}</span>
                    <span>
                      {t("squad.coverageBadge", {
                        starters: coverage.naturalStarters,
                        required: coverage.requiredSlots,
                        bench: coverage.benchOptions,
                      })}
                    </span>
                  </Badge>
                ))}
              </div>
            </div>
          ) : null}
        </div>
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
