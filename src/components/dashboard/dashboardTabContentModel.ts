import type { GameStateData, PlayerSelectionOptions } from "../../store/gameStore";
import type { BoardExpectationView } from "../../store/generated/BoardExpectationView";
import type { ManagerStanding } from "../../store/generated/ManagerStanding";
import type { SeasonTransition } from "../EndOfSeasonScreen";
import {
  DEFAULT_SQUAD_LIST_SORT_STATE,
  DEFAULT_SQUAD_ROSTER_FILTERS,
  type SquadListSortState,
  type SquadRosterFilters,
} from "../squad/SquadRosterView.state";
import type { DashboardNavigateContext } from "./dashboardProfileNavigation";

export interface DashboardTabContentHandlers {
  onSelectPlayer: (id: string, options?: PlayerSelectionOptions) => void;
  onSelectTeam: (id: string) => void;
  onGameUpdate: (state: GameStateData) => void;
  onNavigate: (tab: string, context?: DashboardNavigateContext) => void;
  onSquadListSortChange?: (sortState: SquadListSortState) => void;
  onSquadListFiltersChange?: (filters: SquadRosterFilters) => void;
  onSeasonTransitionChange?: (transition: SeasonTransition | null) => void;
}

/**
 * The tabs that fill the workspace rather than scroll in it: the page never scrolls for them, and
 * their own regions do (layout rule 1's exception; the maintainer's ruling of 4 Nov 2026 for
 * Tactics, whose table, instructions and pitch each scroll inside themselves).
 */
const TABS_THAT_FILL_THE_WORKSPACE: ReadonlySet<string> = new Set(["Tactics"]);

/** Whether `tab` fills the workspace instead of scrolling in it. */
export function tabFillsWorkspace(tab: string): boolean {
  return TABS_THAT_FILL_THE_WORKSPACE.has(tab);
}

export interface DashboardTabContentModel {
  activeTab: string;
  gameState: GameStateData;
  seasonComplete: boolean;
  /** The rollover's ceremony and new-season screen, while they stand in Home's place. */
  seasonTransition: SeasonTransition | null;
  /** The dashboard's one answer for the user's standing: its alert and every tab read the same. */
  managerStanding: ManagerStanding | null;
  /** The dashboard's one answer for the board's target. */
  boardExpectation: BoardExpectationView | null;
  /** Whether both of those have been answered or have failed, and are not still on their way. */
  boardSettled: boolean;
  visitedOnboardingTabs: ReadonlySet<string>;
  squadListSortState: SquadListSortState;
  squadListFilters: SquadRosterFilters;
  initialMessageId: string | null;
  managerId: string;
  handlers: DashboardTabContentHandlers;
}

interface CreateDashboardTabContentModelArgs {
  activeTab: string;
  gameState: GameStateData;
  seasonComplete: boolean;
  seasonTransition?: SeasonTransition | null;
  managerStanding?: ManagerStanding | null;
  boardExpectation?: BoardExpectationView | null;
  boardSettled?: boolean;
  visitedOnboardingTabs: ReadonlySet<string>;
  squadListSortState?: SquadListSortState;
  squadListFilters?: SquadRosterFilters;
  initialMessageId: string | null;
  handlers: DashboardTabContentHandlers;
}

export function createDashboardTabContentModel(
  args: CreateDashboardTabContentModelArgs,
): DashboardTabContentModel {
  return {
    activeTab: args.activeTab,
    gameState: args.gameState,
    seasonComplete: args.seasonComplete,
    seasonTransition: args.seasonTransition ?? null,
    managerStanding: args.managerStanding ?? null,
    boardExpectation: args.boardExpectation ?? null,
    boardSettled: args.boardSettled ?? false,
    visitedOnboardingTabs: args.visitedOnboardingTabs,
    squadListSortState: args.squadListSortState ?? DEFAULT_SQUAD_LIST_SORT_STATE,
    squadListFilters: args.squadListFilters ?? DEFAULT_SQUAD_ROSTER_FILTERS,
    initialMessageId: args.initialMessageId,
    managerId: args.gameState.manager.id,
    handlers: args.handlers,
  };
}
