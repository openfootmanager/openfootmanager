import { useMoraleBands } from "../../hooks/useMoraleBands";
import { useSquadFitness } from "../../hooks/useSquadFitness";
import { clubOvrRevision, useClubOvr } from "../../hooks/useClubOvr";
import type { GameStateData } from "../../store/gameStore";
import { Card, CardHeader, CardBody } from "../ui";
import { formatDateShort, getUserCompetition } from "../../lib/helpers";
import { knownPlayers } from "../../lib/playerKnowledge";
import { useFetchedSquad } from "../../hooks/useFetchedSquad";
import { isFirstTeamSquadPlayer } from "../../lib/playerSquad";
import NextMatchDisplay from "../NextMatchDisplay";
import { resolveBoardObjective, resolveMessage, resolveNewsArticle } from "../../utils/backendI18n";
import {
  getHomeRosterOverview,
  getLeagueDigestArticles,
  getNextOpponentWidgetData,
  getOnboardingCompletionState,
  getRecentResultsForTeam,
  getStandingPosition,
} from "./HomeTab.helpers";
import HomeLeagueDigestCard from "./HomeLeagueDigestCard";
import HomeLeaguePositionCard from "./HomeLeaguePositionCard";
import HomeLatestNewsCard from "./HomeLatestNewsCard";
import HomeNextOpponentCard from "./HomeNextOpponentCard";
import HomeMoraleCard from "./HomeMoraleCard";
import HomeRecentResultsCard from "./HomeRecentResultsCard";
import HomeRecentMessagesCard from "./HomeRecentMessagesCard";
import HomeSquadOverviewCard from "./HomeSquadOverviewCard";
import HomeSeasonStatusCard from "./HomeSeasonStatusCard";
import HomeUnavailablePlayersCard from "./HomeUnavailablePlayersCard";
import { isMessageVisible, isNewsArticleVisible } from "../../utils/newsVisibility";
import { Dumbbell, Mail, Flame, Scale, Feather, Users, Crosshair, UserCog } from "lucide-react";
import { useTranslation } from "react-i18next";
import HomeOnboardingChecklistCard from "./HomeOnboardingChecklistCard";
import JobOpportunitiesCard from "./JobOpportunitiesCard";
import type { BoardExpectationView } from "../../store/generated/BoardExpectationView";
import type { ManagerStanding } from "../../store/generated/ManagerStanding";
import HomeBoardCard from "./HomeBoardCard";

interface HomeTabProps {
  gameState: GameStateData;
  onNavigate?: (tab: string, context?: { messageId?: string }) => void;
  onGameUpdate?: (state: GameStateData) => void;
  visitedOnboardingTabs: ReadonlySet<string>;
  /** The board's warning and its count of its demands; null until the backend has answered. */
  managerStanding: ManagerStanding | null;
  /** The board's target; null until the backend has answered, and with no mandate. */
  boardExpectation: BoardExpectationView | null;
  /** Whether both of those have been answered or have failed, and are not still on their way. */
  boardSettled: boolean;
}

const SCHEDULE_ICONS: Record<string, { icon: React.ReactNode; color: string }> = {
  Intense: { icon: <Flame className="w-3.5 h-3.5" />, color: "text-red-500" },
  Balanced: {
    icon: <Scale className="w-3.5 h-3.5" />,
    color: "text-fg-muted",
  },
  Light: {
    icon: <Feather className="w-3.5 h-3.5" />,
    color: "text-blue-500",
  },
};

export default function HomeTab({
  gameState,
  onNavigate,
  onGameUpdate,
  visitedOnboardingTabs,
  managerStanding,
  boardExpectation,
  boardSettled,
}: HomeTabProps) {
  const { t, i18n } = useTranslation();
  const myTeam = gameState.teams.find((tm) => tm.id === gameState.manager.team_id);
  const [fetchedSquad] = useFetchedSquad(
    myTeam?.id ?? null,
    gameState.clock.current_date,
    gameState,
  );
  const league = getUserCompetition(gameState);
  const roster = myTeam
    ? (fetchedSquad ?? knownPlayers(gameState.players)).filter(
        (p) => p.team_id === myTeam.id && isFirstTeamSquadPlayer(p),
      )
    : [];
  const moraleBands = useMoraleBands();
  const { coldPlayers, hotPlayers, unavailablePlayers } = getHomeRosterOverview(
    roster,
    moraleBands,
  );
  // The backend's Club OVR (`club_rating`), the same number the club's card shows.
  const clubOvr = useClubOvr(myTeam?.id ?? null, clubOvrRevision(gameState, myTeam?.id ?? null));
  // Fitness is the backend's: injured players are not in the squad that can play.
  const fitness = useSquadFitness(gameState);
  const avgCondition =
    fitness?.average_condition != null ? Math.round(fitness.average_condition) : null;
  const avgConditionTone = fitness?.average_status?.tone ?? null;
  const exhaustedCount = fitness?.exhausted_count ?? 0;
  const resolveInjuryName = (injuryName: string): string => {
    if (injuryName.includes(".")) {
      return t(injuryName, { defaultValue: injuryName });
    }

    return t(`common.injuries.${injuryName}`, { defaultValue: injuryName });
  };

  // Current date / season context
  const lang = i18n.language;
  const seasonContext = gameState.season_context;
  const isPreseason = seasonContext.phase === "Preseason";
  const seasonStartLabel = seasonContext.season_start
    ? formatDateShort(seasonContext.season_start, lang)
    : null;
  const transferWindow = seasonContext.transfer_window;
  const transferWindowVariant =
    transferWindow.status === "DeadlineDay"
      ? "danger"
      : transferWindow.status === "Open"
        ? "success"
        : "neutral";
  const transferWindowSummary =
    transferWindow.status === "DeadlineDay"
      ? t("season.windowClosesToday")
      : transferWindow.status === "Open" && transferWindow.days_remaining !== null
        ? t("season.windowClosesInDays", {
            count: transferWindow.days_remaining,
          })
        : transferWindow.status === "Closed" && transferWindow.days_until_opens !== null
          ? t("season.windowOpensInDays", {
              count: transferWindow.days_until_opens,
            })
          : t("season.windowClosed");

  const myStanding =
    !isPreseason && league && myTeam ? getStandingPosition(league, myTeam.id) : null;
  const myStandingData =
    !isPreseason && league && myTeam
      ? (league.standings.find((s) => s.team_id === myTeam.id) ?? null)
      : null;

  const recentResults = getRecentResultsForTeam(gameState, myTeam?.id ?? null);

  // Training schedule
  const schedule = myTeam?.training_schedule || "Balanced";
  const schedIcons = SCHEDULE_ICONS[schedule] || SCHEDULE_ICONS.Balanced;
  const schedLabel = t(`common.trainingSchedules.${schedule}`, schedule);
  const focus = myTeam?.training_focus || "Physical";

  // Latest news — the filter copies before the sort; gameState.news is the store's array.
  const latestNews = (gameState.news || [])
    .filter((article) => isNewsArticleVisible(article.date, gameState.clock?.current_date))
    .sort((a, b) => b.date.localeCompare(a.date))
    .slice(0, 2)
    .map(resolveNewsArticle);
  const recentMessages = (gameState.messages || [])
    .filter((message) => isMessageVisible(message.date, gameState.clock?.current_date))
    .slice(0, 4)
    .map(resolveMessage);
  const nextOpponent = getNextOpponentWidgetData(gameState, t);
  const leagueDigestArticles = getLeagueDigestArticles(gameState).map(resolveNewsArticle);
  const boardObjectives = (gameState.board_objectives || []).map(resolveBoardObjective);
  const onboardingState = getOnboardingCompletionState(gameState, visitedOnboardingTabs);

  const onboardingSteps = [
    {
      id: "squad",
      done: onboardingState.hasVisitedSquadPage,
      label: t("onboarding.reviewSquad"),
      description: t("onboarding.reviewSquadDesc"),
      tab: "Squad",
      icon: <Users className="w-4 h-4" />,
    },
    {
      id: "staff",
      done: onboardingState.hasVisitedStaffPage,
      label: t("onboarding.hireStaff"),
      description: t("onboarding.hireStaffDesc"),
      tab: "Staff",
      icon: <UserCog className="w-4 h-4" />,
    },
    {
      id: "tactics",
      done: onboardingState.hasVisitedTacticsPage,
      label: t("onboarding.setTactics"),
      description: t("onboarding.setTacticsDesc"),
      tab: "Tactics",
      icon: <Crosshair className="w-4 h-4" />,
    },
    {
      id: "training",
      done: onboardingState.hasVisitedTrainingPage,
      label: t("onboarding.configTraining"),
      description: t("onboarding.configTrainingDesc"),
      tab: "Training",
      icon: <Dumbbell className="w-4 h-4" />,
    },
    {
      id: "inbox",
      done: onboardingState.hasReadInbox,
      label: t("onboarding.readMessages"),
      description: t("onboarding.readMessagesDesc"),
      tab: "Inbox",
      icon: <Mail className="w-4 h-4" />,
    },
  ];
  const completedSteps = onboardingState.completedSteps;

  const hasMoraleHighlights =
    roster.length > 0 && (hotPlayers.length > 0 || coldPlayers.length > 0);

  // The card moves after a first hire. A stable key keeps the club's answer on screen.
  const jobs = onGameUpdate && (
    <JobOpportunitiesCard
      key="jobs"
      gameState={gameState}
      onGameUpdate={onGameUpdate}
      hideWhenEmpty={!!myTeam}
    />
  );

  return (
    <div className="flex flex-col gap-5">
      {myTeam && isPreseason && (
        <HomeSeasonStatusCard
          phase={seasonContext.phase}
          seasonStartLabel={seasonStartLabel}
          daysUntilSeasonStart={seasonContext.days_until_season_start}
          transferWindowStatus={transferWindow.status}
          transferWindowVariant={transferWindowVariant}
          transferWindowSummary={transferWindowSummary}
          transferWindowOpensOn={transferWindow.opens_on}
          transferWindowClosesOn={transferWindow.closes_on}
          lang={lang}
        />
      )}

      {/* Onboarding — Getting Started Checklist */}
      {myTeam && onboardingState.showOnboarding && completedSteps < onboardingSteps.length && (
        <HomeOnboardingChecklistCard
          completedSteps={completedSteps}
          totalSteps={onboardingSteps.length}
          steps={onboardingSteps}
          onNavigate={onNavigate}
        />
      )}

      {myTeam ? (
        <>
          {/* Row 1: Next Match (3/4) + League Position (1/4) */}
          <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-4 gap-5">
            <Card accent="primary" className="md:col-span-2 lg:col-span-3">
              <CardHeader>{t("home.nextMatch")}</CardHeader>
              <CardBody>
                <NextMatchDisplay gameState={gameState} />
              </CardBody>
            </Card>

            <HomeLeaguePositionCard
              isPreseason={isPreseason}
              phase={seasonContext.phase}
              seasonStartLabel={seasonStartLabel}
              myStanding={myStanding}
              myStandingData={myStandingData}
              teamForm={myTeam?.form ?? []}
              onNavigate={onNavigate}
            />
          </div>

          {/* Row 2: Four secondary cards */}
          <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-5">
            <HomeNextOpponentCard nextOpponent={nextOpponent} lang={lang} onNavigate={onNavigate} />
            <HomeSquadOverviewCard
              avgCondition={avgCondition}
              avgConditionTone={avgConditionTone}
              clubOvr={clubOvr}
              exhaustedCount={exhaustedCount}
              scheduleIcon={schedIcons.icon}
              scheduleColorClass={schedIcons.color}
              scheduleLabel={schedLabel}
              focus={focus}
              onNavigate={onNavigate}
            />
            <HomeRecentResultsCard
              recentResults={recentResults}
              teams={gameState.teams}
              onNavigate={onNavigate}
            />
            <HomeLatestNewsCard
              articles={latestNews}
              teams={gameState.teams}
              lang={lang}
              onNavigate={onNavigate}
            />
          </div>

          {jobs}

          <HomeBoardCard
            expectation={boardExpectation}
            standing={managerStanding}
            settled={boardSettled}
            objectives={boardObjectives}
            satisfaction={gameState.manager.satisfaction}
            competitions={gameState.competitions}
          />

          <HomeUnavailablePlayersCard
            players={unavailablePlayers}
            resolveInjuryName={resolveInjuryName}
            onNavigate={onNavigate}
          />

          {/* Row 3: League Digest + Morale */}
          <div className={`grid grid-cols-1 gap-5 ${hasMoraleHighlights ? "md:grid-cols-2" : ""}`}>
            <HomeLeagueDigestCard
              articles={leagueDigestArticles}
              lang={lang}
              onNavigate={onNavigate}
            />
            {hasMoraleHighlights && (
              <HomeMoraleCard
                hotPlayers={hotPlayers}
                coldPlayers={coldPlayers}
                onNavigate={onNavigate}
              />
            )}
          </div>
        </>
      ) : (
        <>
          <HomeLeaguePositionCard
            isPreseason={isPreseason}
            phase={seasonContext.phase}
            seasonStartLabel={seasonStartLabel}
            myStanding={myStanding}
            myStandingData={myStandingData}
            teamForm={[]}
            onNavigate={onNavigate}
          />
          {jobs}
        </>
      )}

      <HomeRecentMessagesCard messages={recentMessages} lang={lang} onNavigate={onNavigate} />
    </div>
  );
}
