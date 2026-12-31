import { useSquadFitness } from "../hooks/useSquadFitness";
import { prefetchFamiliarity, useFamiliarityRevision } from "../hooks/useFamiliarity";
import { useClubLineup } from "../hooks/useTacticsLineupProjection";
import { useEffect, useState } from "react";
import type { JSX } from "react";
import { useNavigate } from "react-router-dom";
import { resolveBackendError } from "../utils/backendI18n";
import { useCareerActions } from "../components/dashboard/useCareerActions";
import { useActiveCareer } from "../components/dashboard/useActiveCareer";
import { dashboardAdvanceControls } from "../components/dashboard/dashboardAdvanceControls";
import { type GameStateData, useGameStore } from "../store/gameStore";
import { Spinner } from "../components/ui";
import DashboardHeader from "../components/dashboard/DashboardHeader";
import DashboardOverlays from "../components/dashboard/DashboardOverlays";
import FiredModal from "../components/dashboard/FiredModal";
import DashboardSidebar from "../components/dashboard/DashboardSidebar";
import DashboardWorkspaceContent from "../components/dashboard/DashboardWorkspaceContent";
import { useRetiredPlayer } from "../components/playerProfile/useRetiredPlayer";
import {
  createDashboardProfileNavigationState,
  dashboardTitle,
  hasDashboardProfileHistory,
} from "../components/dashboard/dashboardProfileNavigation";
import {
  useClubTabRedirect,
  useDashboardNavigation,
} from "../components/dashboard/useDashboardNavigation";
import { createDashboardTabContentModel } from "../components/dashboard/dashboardTabContentModel";
import { useSquadListState } from "../components/squad/SquadRosterView.state";
import { useDashboardPageVisits } from "../components/dashboard/useDashboardPageVisits";
import {
  getDashboardAlerts,
  clubCompetitionLabel,
  getManagerTeamName,
  todayMatch,
  getUnreadMessagesCount,
} from "../components/dashboard/dashboardHelpers";
import { boardWarningAlert } from "../components/dashboard/boardWarningAlert";
import { useSeasonTransition } from "../components/dashboard/useSeasonTransition";
import { useWarningToAnnounce } from "../components/dashboard/useWarningToAnnounce";
import { hasBoardCard } from "../components/home/boardCardId";
import { useBoardExpectation } from "../components/home/useBoardExpectation";
import { useManagerStanding } from "../components/manager/useManagerStanding";
import { type MatchModeType, useAdvanceTime } from "../hooks/useAdvanceTime";
import { formatDate, formatDateFull } from "../lib/helpers";
import { useTranslation } from "react-i18next";
import { useClubLeagueStanding } from "../components/teamProfile/useClubLeagueStanding";
import { useSettingsStore } from "../store/settingsStore";
import { useDashboardFinance } from "../components/dashboard/useDashboardFinance";
import { isSeasonComplete } from "../lib/seasonContext";

function useMatchDayLog(
  gameState: GameStateData | null,
  { todayMatchFixture, hasMatchToday }: ReturnType<typeof todayMatch>,
  matchMode: MatchModeType,
) {
  useEffect(() => {
    if (!gameState) {
      return;
    }

    console.info("[Dashboard] matchDayStatus", {
      currentDate: gameState.clock.current_date,
      fixtureDate: todayMatchFixture?.date ?? null,
      fixtureId: todayMatchFixture?.id ?? null,
      fixtureStatus: todayMatchFixture?.status ?? null,
      hasMatchToday,
      managerTeamId: gameState.manager.team_id,
      matchMode,
    });
  }, [gameState, hasMatchToday, matchMode, todayMatchFixture]);
}

interface DashboardProps {
  /** The tab it opens on. The app always opens on Home; the dev page harness mounts other pages. */
  initialTab?: string;
  /** A player whose profile it opens on; the dev page harness mounts one. */
  initialPlayerId?: string;
}

export default function Dashboard({
  initialTab = "Home",
  initialPlayerId,
}: DashboardProps): JSX.Element {
  const navigate = useNavigate();
  const {
    hasActiveGame,
    managerName,
    gameState,
    sessionState,
    setGameState,
    clearGame,
    isDirty,
    markClean,
  } = useGameStore();
  const { t } = useTranslation();
  // The club's slots as the backend has them, shared with every other screen that asks.
  const clubLineupAnswer = useClubLineup(gameState);
  const clubLineup = clubLineupAnswer.lineup;
  // Asked for at mount, next to the position table, so the squad and tactics screens find it there.
  const familiarityRevision = useFamiliarityRevision();
  useEffect(() => prefetchFamiliarity(familiarityRevision), [familiarityRevision]);
  const { settings, loaded: settingsLoaded, loadSettings, updateSettings } = useSettingsStore();

  // Load settings on mount
  useEffect(() => {
    if (!settingsLoaded) loadSettings();
  }, [settingsLoaded, loadSettings]);
  const [saveError, setSaveError] = useState<unknown>(null);
  const [profileNavigation, setProfileNavigation] = useState(() =>
    createDashboardProfileNavigationState(initialTab, initialPlayerId ?? null),
  );
  // The roster's sort and filters have this one owner, and a different career starts them afresh.
  const squadList = useSquadListState(gameState?.career_token ?? 0);
  const squadFitness = useSquadFitness(gameState);
  // Asked once here for the alert and for the tab that shows them, so the two never disagree.
  const standingAnswer = useManagerStanding(gameState);
  const expectationAnswer = useBoardExpectation(gameState);
  const managerStanding = standingAnswer.value;
  const boardExpectation = expectationAnswer.value;
  const warningToAnnounce = useWarningToAnnounce(gameState, managerStanding?.warning ?? null);
  const { transition: seasonTransition, changeTransition: changeSeasonTransition } =
    useSeasonTransition(gameState?.career_token ?? 0);
  const currentFinanceVerdict = useDashboardFinance(gameState);

  const activeSaveId = useActiveCareer(hasActiveGame, setGameState, clearGame, navigate);

  const isUnemployed = gameState?.manager.team_id === null;
  const match = todayMatch(gameState, t);
  const { hasMatchToday } = match;
  useMatchDayLog(gameState, match, settings.default_match_mode);

  const visitedOnboardingTabs = useDashboardPageVisits(
    gameState,
    activeSaveId,
    profileNavigation.activeTab,
  );

  useClubTabRedirect(isUnemployed, profileNavigation.activeTab, setProfileNavigation);

  // The backend decides this, because it is the same answer
  // `advance_to_next_season` enforces before it will roll the season over.
  // Deriving it here from `competitions[0]` asked whichever competition sorted
  // first — a foreign league on another calendar — so an English career whose
  // season ended in April waited on an Argentine Apertura running to October,
  // the end-of-season screen never appeared, and the player could not continue.
  const seasonComplete = gameState ? isSeasonComplete(gameState) : false;

  const advance = useAdvanceTime(
    setGameState,
    hasMatchToday,
    settings.default_match_mode,
    settingsLoaded,
    isUnemployed ?? false,
    settings.continue_to_next_event,
    setSaveError,
  );

  const careerActions = useCareerActions(isDirty, markClean, clearGame, navigate, setSaveError);

  const controls = dashboardAdvanceControls(advance, t);

  const navigation = useDashboardNavigation(setProfileNavigation);

  function handleNavigateSettings(): void {
    navigate("/settings", { state: { from: "/dashboard" } });
  }

  const clubStanding = useClubLeagueStanding(
    gameState?.manager.team_id ?? "",
    gameState?.clock.current_date ?? "",
  );
  // A profile opened on a player who is in no roster is a retired one: fetched once here, for the
  // page and for the top bar's title.
  const openPlayerId = profileNavigation.selectedPlayerId;
  const retiredPlayer = useRetiredPlayer(
    openPlayerId !== null && !gameState?.players.some((player) => player.id === openPlayerId)
      ? openPlayerId
      : null,
  );

  if (!gameState) {
    return (
      <div className="flex min-h-screen items-center justify-center bg-page">
        <div role="status" className="flex flex-col items-center gap-3">
          <Spinner decorative className="h-8 w-8 border-4 border-primary-700" />
          <span className="font-heading text-body uppercase tracking-label text-fg-muted">
            {t("dashboard.loading")}
          </span>
        </div>
      </div>
    );
  }

  const currentDate = formatDateFull(gameState.clock.current_date, settings.language);
  const currentDateShort = formatDate(gameState.clock.current_date, settings.language);
  const unreadMessagesCount =
    sessionState?.unread_messages_count ?? getUnreadMessagesCount(gameState);
  const myTeamName = getManagerTeamName(gameState);
  const myCompetitionName = clubCompetitionLabel(gameState, clubStanding.standing, t);
  // The board's warning leads: it is the one that can cost the manager the job.
  const homeShowsBoardCard =
    gameState.manager.team_id !== null &&
    !seasonComplete &&
    seasonTransition === null &&
    hasBoardCard(boardExpectation, gameState.board_objectives ?? []);
  const boardAlert = boardWarningAlert(managerStanding, homeShowsBoardCard, t);
  const dashboardAlerts = [
    ...(boardAlert ? [boardAlert] : []),
    ...getDashboardAlerts(
      gameState,
      hasMatchToday,
      t,
      currentFinanceVerdict,
      squadFitness,
      clubLineup,
      clubLineupAnswer.failed,
    ),
  ];
  const hasProfileHistory = hasDashboardProfileHistory(profileNavigation);
  const headerTitle = dashboardTitle(profileNavigation, gameState, retiredPlayer, t);
  const dashboardTabContentModel = createDashboardTabContentModel({
    activeTab: profileNavigation.activeTab,
    gameState,
    seasonComplete,
    seasonTransition,
    managerStanding,
    boardExpectation,
    boardSettled: standingAnswer.settled && expectationAnswer.settled,
    visitedOnboardingTabs,
    squadListSortState: squadList.sort,
    squadListFilters: squadList.filters,
    initialMessageId: profileNavigation.initialMessageId,
    handlers: {
      ...navigation.links,
      onGameUpdate: setGameState,
      onSquadListSortChange: squadList.setSort,
      onSquadListFiltersChange: squadList.setFilters,
      onSeasonTransitionChange: changeSeasonTransition,
    },
  });

  return (
    <div className="flex min-h-screen bg-page">
      <DashboardSidebar
        activeTab={profileNavigation.activeTab}
        width={settings.sidebar_width}
        behaviour={settings.sidebar_behaviour}
        collapsed={settings.sidebar_collapsed}
        onNavClick={navigation.onNavClick}
        onToggleCollapse={() => {
          void updateSettings({ sidebar_collapsed: !settings.sidebar_collapsed });
        }}
        unreadMessagesCount={unreadMessagesCount}
        todayHasMatch={hasMatchToday}
        managerName={managerName}
        teamName={myTeamName}
        competitionName={myCompetitionName}
        onNavigateSettings={handleNavigateSettings}
        isUnemployed={isUnemployed ?? false}
        onExitClick={careerActions.onExitClick}
      />

      <DashboardOverlays
        {...controls.overlays}
        {...careerActions.confirmations}
        handleNavigate={navigation.links.onNavigate}
        teams={gameState.teams}
        todayMatchFixture={match.todayMatchFixture}
        todayMatchCompetitionName={match.todayMatchCompetitionName}
      />
      <FiredModal />

      {/* Main Content Area */}
      {/* min-w-0: a wide page (a table) must not widen <main>, and with it the window (layout rule L1). */}
      <main className="flex h-screen min-w-0 flex-1 flex-col overflow-hidden">
        {saveError !== null ? (
          <p
            role="alert"
            className="m-3 rounded-lg border border-line bg-warning-tint px-4 py-3 text-body text-warning"
          >
            {resolveBackendError(saveError)}
          </p>
        ) : null}
        {/* Always here and apart from the alert, whose words also change with the board's concern:
            this says a warning only as it arrives or worsens, wherever the player's focus is. */}
        <p role="status" className="sr-only">
          {warningToAnnounce === "warned" && t("manager.boardWarned")}
          {warningToAnnounce === "final_warning" && t("manager.boardFinalWarning")}
        </p>
        <DashboardHeader
          title={headerTitle}
          currentDate={currentDate}
          currentDateShort={currentDateShort}
          hasProfileHistory={hasProfileHistory}
          hasMatchToday={hasMatchToday}
          {...controls.header}
          {...careerActions.saveButton}
          players={gameState.players}
          {...navigation.header}
          seasonComplete={seasonComplete}
          isUnemployed={isUnemployed ?? false}
          teams={gameState.teams}
        />

        <DashboardWorkspaceContent
          dashboardAlerts={dashboardAlerts}
          gameState={gameState}
          profileNavigation={profileNavigation}
          retiredPlayer={retiredPlayer}
          dashboardTabContentModel={dashboardTabContentModel}
          {...navigation.links}
          onGameUpdate={setGameState}
          isUnemployed={isUnemployed ?? false}
        />
      </main>
    </div>
  );
}
