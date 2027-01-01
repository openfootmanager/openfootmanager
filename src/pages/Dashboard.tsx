import { useSquadFitness } from "../hooks/useSquadFitness";
import { prefetchFamiliarity, useFamiliarityRevision } from "../hooks/useFamiliarity";
import { useClubLineup } from "../hooks/useTacticsLineupProjection";
import { useEffect, useRef, useState } from "react";
import type { JSX } from "react";
import { useNavigate } from "react-router-dom";
import { resolveBackendError } from "../utils/backendI18n";
import { useCareerActions } from "../components/dashboard/useCareerActions";
import { useActiveCareer } from "../components/dashboard/useActiveCareer";
import { dashboardAdvanceControls } from "../components/dashboard/dashboardAdvanceControls";
import { type GameStateData, useGameStore } from "../store/gameStore";
import type { BoardWarning } from "../store/generated/BoardWarning";
import { Button, Card, CardBody, Spinner } from "../components/ui";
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
  dashboardPageAlerts,
  clubCompetitionLabel,
  getManagerTeamName,
  todayMatch,
  getUnreadMessagesCount,
} from "../components/dashboard/dashboardHelpers";
import { useDashboardBoard } from "../components/dashboard/useDashboardBoard";
import { type MatchModeType, useAdvanceTime } from "../hooks/useAdvanceTime";
import { formatDate, formatDateFull } from "../lib/helpers";
import { useTranslation } from "react-i18next";
import { useClubLeagueStanding } from "../components/teamProfile/useClubLeagueStanding";
import { useSettingsStore } from "../store/settingsStore";
import { useDashboardFinance } from "../components/dashboard/useDashboardFinance";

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

function DashboardLoading({ label }: { label: string }) {
  return (
    <div className="flex min-h-screen items-center justify-center bg-page">
      <div role="status" className="flex flex-col items-center gap-3">
        <Spinner decorative className="h-8 w-8 border-4 border-primary-700" />
        <span className="font-heading text-body uppercase tracking-label text-fg-muted">
          {label}
        </span>
      </div>
    </div>
  );
}

function DashboardLoadError({
  error,
  onRetry,
  onExit,
}: {
  error: unknown;
  onRetry: () => void;
  onExit: () => void;
}) {
  const { t } = useTranslation();
  const reason = resolveBackendError(error);
  const alert = useRef<HTMLDivElement>(null);
  useEffect(() => {
    alert.current?.focus();
  }, []);

  return (
    <main className="flex min-h-screen items-center justify-center bg-page p-6">
      <Card className="w-full max-w-lg">
        <CardBody>
          <div ref={alert} role="alert" tabIndex={-1} className="rounded-md outline-offset-8">
            <h1 className="font-heading text-title font-bold uppercase tracking-label text-fg">
              {t("errors.title")}
            </h1>
            {reason ? <p className="mt-2 wrap-anywhere text-body text-danger">{reason}</p> : null}
          </div>
          <div className="mt-6 flex flex-wrap gap-3">
            <Button onClick={onRetry}>{t("errorBoundary.retry")}</Button>
            <Button variant="outline" onClick={onExit}>
              {t("worldEditor.home.backToMenu")}
            </Button>
          </div>
        </CardBody>
      </Card>
    </main>
  );
}

function DashboardNotices({
  saveError,
  warningToAnnounce,
  t,
}: {
  saveError: unknown;
  warningToAnnounce: BoardWarning;
  t: (key: string) => string;
}) {
  return (
    <>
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
    </>
  );
}

interface DashboardProps {
  /** The tab it opens on. The app always opens on Home; the dev page harness mounts other pages. */
  initialTab?: string;
  /** A player whose profile it opens on; the dev page harness mounts one. */
  initialPlayerId?: string;
  /** A message the Inbox tab opens on; the dev page harness mounts one. */
  initialMessageId?: string;
}

export default function Dashboard({
  initialTab = "Home",
  initialPlayerId,
  initialMessageId,
}: DashboardProps): JSX.Element {
  const navigate = useNavigate();
  const { hasActiveGame, gameState, sessionState, setGameState, clearGame, isDirty, markClean } =
    useGameStore();
  const { t } = useTranslation();
  // The club's slots as the backend has them, shared with every other screen that asks.
  const clubLineupAnswer = useClubLineup(gameState);
  // Asked for at mount, next to the position table, so the squad and tactics screens find it there.
  const familiarityRevision = useFamiliarityRevision();
  useEffect(() => prefetchFamiliarity(familiarityRevision), [familiarityRevision]);
  const { settings, loaded: settingsLoaded, loadSettings, updateSettings } = useSettingsStore();

  useEffect(() => {
    if (!settingsLoaded) loadSettings();
  }, [settingsLoaded, loadSettings]);

  // Manual and automatic saves share one alert. The advance effects precede the close listener.
  const [saveError, setSaveError] = useState<unknown>(null);
  const [profileNavigation, setProfileNavigation] = useState(() =>
    createDashboardProfileNavigationState(
      initialTab,
      initialPlayerId ?? null,
      initialMessageId ?? null,
    ),
  );
  // The roster's sort and filters have this one owner, and a different career starts them afresh.
  const squadList = useSquadListState(gameState?.career_token ?? 0);
  const squadFitness = useSquadFitness(gameState);
  const board = useDashboardBoard(gameState);
  const currentFinanceVerdict = useDashboardFinance(gameState);

  const career = useActiveCareer(hasActiveGame, setGameState, clearGame, navigate);

  const isUnemployed = gameState?.manager.team_id === null;
  const match = todayMatch(gameState, t);
  const { hasMatchToday } = match;
  useMatchDayLog(gameState, match, settings.default_match_mode);

  const { activeTab } = profileNavigation;
  const visitedOnboardingTabs = useDashboardPageVisits(gameState, career.activeSaveId, activeTab);
  useClubTabRedirect(isUnemployed, activeTab, setProfileNavigation);

  const advance = useAdvanceTime(
    setGameState,
    hasMatchToday,
    settings.default_match_mode,
    settingsLoaded,
    isUnemployed,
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
    gameState?.clock.current_date ?? null,
  );

  if (!gameState) {
    const { isExitingToMenu, handleExitToMenu } = careerActions.confirmations;
    if (isExitingToMenu) return <DashboardLoading label={t("exitConfirm.savingMessage")} />;
    if (career.loadFailure) {
      return (
        <DashboardLoadError
          error={saveError ?? career.loadFailure.reason}
          onRetry={() => {
            setSaveError(null);
            void career.retry();
          }}
          onExit={handleExitToMenu}
        />
      );
    }
    return <DashboardLoading label={t("dashboard.loading")} />;
  }

  const currentDate = formatDateFull(gameState.clock.current_date, settings.language);
  const currentDateShort = formatDate(gameState.clock.current_date, settings.language);
  const unreadMessagesCount =
    sessionState?.unread_messages_count ?? getUnreadMessagesCount(gameState);
  const myTeamName = getManagerTeamName(gameState);
  const myCompetitionName = clubCompetitionLabel(gameState, clubStanding.standing, t);
  const hasProfileHistory = hasDashboardProfileHistory(profileNavigation);
  const headerTitle = dashboardTitle(profileNavigation, gameState, retiredPlayer, t);
  const dashboardTabContentModel = createDashboardTabContentModel({
    activeTab,
    gameState,
    ...board.home,
    visitedOnboardingTabs,
    squadListSortState: squadList.sort,
    squadListFilters: squadList.filters,
    initialMessageId: profileNavigation.initialMessageId,
    handlers: {
      ...navigation.links,
      onGameUpdate: setGameState,
      onSquadListSortChange: squadList.setSort,
      onSquadListFiltersChange: squadList.setFilters,
      onSeasonTransitionChange: board.changeSeasonTransition,
    },
  });

  const dashboardAlerts = dashboardPageAlerts(
    dashboardTabContentModel,
    hasMatchToday,
    t,
    currentFinanceVerdict,
    squadFitness,
    clubLineupAnswer,
  );

  return (
    <div className="flex min-h-screen bg-page">
      <DashboardSidebar
        activeTab={activeTab}
        width={settings.sidebar_width}
        behaviour={settings.sidebar_behaviour}
        collapsed={settings.sidebar_collapsed}
        onNavClick={navigation.onNavClick}
        onToggleCollapse={() => {
          void updateSettings({ sidebar_collapsed: !settings.sidebar_collapsed });
        }}
        unreadMessagesCount={unreadMessagesCount}
        todayHasMatch={hasMatchToday}
        managerName={gameState.manager.display_name}
        teamName={myTeamName}
        competitionName={myCompetitionName}
        onNavigateSettings={handleNavigateSettings}
        isUnemployed={isUnemployed}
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

      {/* min-w-0: a wide page (a table) must not widen <main>, and with it the window (layout rule L1). */}
      <main className="flex h-screen min-w-0 flex-1 flex-col overflow-hidden">
        <DashboardNotices saveError={saveError} warningToAnnounce={board.warningToAnnounce} t={t} />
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
          seasonComplete={board.home.seasonComplete}
          isUnemployed={isUnemployed}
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
          isUnemployed={isUnemployed}
        />
      </main>
    </div>
  );
}
