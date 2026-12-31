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
import type { PlayerAttribute } from "../../lib/playerAttributes";
import { useTranslation } from "react-i18next";
import type { ContextMenuItem } from "../ContextMenu";
import { useSquadMatches } from "./useSquadMatches";
import { useSquadRosterLineup } from "./SquadRosterView.lineup";
import { useSquadPlayerActions } from "./SquadRosterView.menu";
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
  const { i18n } = useTranslation();
  const [view, setView] = useListView();
  const [attributeColumns, setAttributeColumns] = useSquadColumns();
  const filters = useSquadRosterFilters(filterControl);
  const { query, statusFilter } = filters;
  const [localSortState, setLocalSortState] = useState<SquadListSortState>(
    DEFAULT_SQUAD_LIST_SORT_STATE,
  );

  const lineup = useSquadRosterLineup(gameState, team, players, squadAnswered);
  const { roster, startingXiIds, isStarter, canGradeLineup } = lineup;
  const riskLevelOf = useContractRiskLevels(roster, clockDate);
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

  // Search, position, age and rating are the backend's one players query, asked again when the
  // game or the eleven (which decides where each starter plays) changes.
  const matches = useSquadMatches(
    query,
    `${gameState ? gameKnowledgeRevision(gameState) : ""}|${gameState?.revision}|${startingXiIds.join(",")}`,
  );

  const filteredRoster = sortSquadRoster(
    roster.filter(
      (player) =>
        (!matches.ids || matches.ids.has(player.id)) && lineup.matchesStatus(player, statusFilter),
    ),
    activeSortState,
    { isStarter, positionRankOf: lineup.positionRankOf },
    i18n.language,
  );

  const { menuItemsFor, actionError } = useSquadPlayerActions(
    lineup,
    riskLevelOf,
    onSelectPlayer,
    onMutationComplete,
  );

  const list: SquadRosterListProps = {
    players: filteredRoster,
    teamName: team.name,
    isStarter,
    deployedPositionOf: lineup.deployedPositionOf,
    riskLevelOf,
    menuItemsFor,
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
        counts={lineup.counts}
        shown={filteredRoster.length}
        view={view}
        setView={setView}
        attributeColumns={attributeColumns}
        chooseColumns={chooseColumns}
      />

      <Card>
        <SquadCoverage
          teamName={team.name}
          formation={lineup.formation}
          activePlayStyle={team.play_style || "Balanced"}
          shown={filteredRoster.length}
          total={roster.length}
          roleCoverage={canGradeLineup ? lineup.roleCoverage : null}
          thinCoverageCount={lineup.counts.thinCoverageCount}
        />
        {view === "cards" ? (
          <SquadCardsView {...list} kit={team.colors} />
        ) : (
          <SquadRosterTable {...list} />
        )}
      </Card>

      {actionError ? (
        <div
          role="alert"
          className="rounded-lg border border-danger bg-danger-tint px-4 py-3 text-body text-danger"
        >
          {actionError}
        </div>
      ) : null}
    </div>
  );
}
