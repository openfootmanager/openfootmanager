import type { ClubAnswer } from "../../hooks/useClubAnswer";
import { hasBoardCard } from "../home/boardCardId";
import { boardWarningAlert } from "./boardWarningAlert";
import type { DashboardTabContentModel } from "./dashboardTabContentModel";
import type { TFunction } from "i18next";
import type { SquadFitness } from "../../services/squadService";
import type { FixtureData, GamePlayerData, GameStateData, TeamData } from "../../store/gameStore";
import { formatVal } from "../../lib/helpers";
import { competitionDisplayName } from "../../lib/competitionName";
import { getAllCompetitions, getClubFixtures, getFixtureCompetitionName } from "../../lib/fixtures";
import type { TeamFinanceSnapshotData } from "../../services/financeService";
import type { TimeBlocker } from "../../store/generated/TimeBlocker";
import { getBlockerText } from "../../utils/blockerUtils";
import { isMessageVisible } from "../../utils/newsVisibility";

export interface DashboardAlert {
  id: string;
  text: string;
  /** The tab it opens; null when there is nothing to open, and the alert is only a notice. */
  tab: string | null;
  /** The id of the part of that tab the alert is about, when it is not the tab as a whole. */
  sectionId?: string;
  severity: "warn" | "info";
}

export interface DashboardSearchResults {
  matchedPlayers: GamePlayerData[];
  matchedTeams: TeamData[];
}

type DashboardAlertTranslator = (key: string, options?: Record<string, unknown>) => string;
type DashboardFinanceVerdict = Pick<
  TeamFinanceSnapshotData,
  | "cashRunwayWeeks"
  | "currentlyInDebt"
  | "runwayStatus"
  | "wageBudgetStatus"
  | "wageBudgetUsagePercent"
>;

export function getTodayMatchFixture(gameState: GameStateData): FixtureData | null {
  const today = gameState.clock.current_date.split("T")[0];

  return (
    getClubFixtures(gameState).find(
      (fixture) => fixture.date === today && fixture.status === "Scheduled",
    ) ?? null
  );
}

export function getUnreadMessagesCount(gameState: GameStateData): number {
  return gameState.messages.filter(
    (message) => !message.read && isMessageVisible(message.date, gameState.clock?.current_date),
  ).length;
}

/**
 * The name of the competition the club's standing is in, for the always-visible sidebar. Which
 * competition counts is the backend's call (it ships the standing); this only picks the wording:
 * the translated display name when the game carries that competition, else the backend's own name.
 */
export function clubCompetitionLabel(
  gameState: GameStateData,
  standing: { competition_id: string; competition_name: string } | null,
  t: DashboardAlertTranslator,
): string | null {
  if (!standing) {
    return null;
  }

  const competition = getAllCompetitions(gameState).find(
    (candidate) => candidate.id === standing.competition_id,
  );

  return competition ? competitionDisplayName(competition, t) : standing.competition_name || null;
}

export function getManagerTeamName(gameState: GameStateData): string | null {
  return gameState.teams.find((team) => team.id === gameState.manager.team_id)?.name ?? null;
}

export function getDashboardSearchResults(
  gameState: Pick<GameStateData, "players" | "teams">,
  query: string,
): DashboardSearchResults {
  const normalizedQuery = query.trim().toLowerCase();

  if (normalizedQuery.length < 2) {
    return {
      matchedPlayers: [],
      matchedTeams: [],
    };
  }

  return {
    matchedPlayers: gameState.players
      .filter((player) => {
        return (
          player.full_name.toLowerCase().includes(normalizedQuery) ||
          player.match_name.toLowerCase().includes(normalizedQuery)
        );
      })
      .slice(0, 5),
    matchedTeams: gameState.teams
      .filter((team) => {
        return (
          team.name.toLowerCase().includes(normalizedQuery) ||
          team.short_name.toLowerCase().includes(normalizedQuery)
        );
      })
      .slice(0, 4),
  };
}

/**
 * The blockers about putting out a side. The others (contracts) are left to Continue and to the
 * pages they are about.
 */
const BLOCKERS_ABOUT_THE_ELEVEN: ReadonlySet<string> = new Set([
  "injured_xi",
  "incomplete_xi",
  "squad_size_crisis",
]);

/** What the backend says stops time over the eleven, in the words Continue uses for it. */
function elevenAlerts(
  { value: blockers, settled }: ClubAnswer<TimeBlocker[]>,
  hasMatchToday: boolean,
  t: DashboardAlertTranslator,
): DashboardAlert[] {
  if (blockers === null) {
    // Silence would read as a side that is ready, so an answer that could not be had is said.
    return settled
      ? [
          {
            id: "lineup_unavailable",
            text: t("dashboard.alerts.lineupUnavailable"),
            tab: "Squad",
            severity: "warn",
          },
        ]
      : [];
  }

  const alerts: DashboardAlert[] = blockers
    .filter((blocker) => BLOCKERS_ABOUT_THE_ELEVEN.has(blocker.id))
    .map((blocker) => ({
      id: blocker.id,
      text: getBlockerText(blocker),
      tab: blocker.tab,
      severity: blocker.severity,
    }));
  if (hasMatchToday && blockers.some((blocker) => blocker.id === "incomplete_xi")) {
    alerts.push({
      id: "matchxi",
      text: t("dashboard.alerts.matchTodayStartingXi"),
      tab: "Squad",
      severity: "warn",
    });
  }
  return alerts;
}

export function getDashboardAlerts(
  gameState: GameStateData,
  hasMatchToday: boolean,
  t: DashboardAlertTranslator,
  financeSnapshot?: DashboardFinanceVerdict | null,
  fitness?: SquadFitness | null,
  blockers: ClubAnswer<TimeBlocker[]> = { value: null, settled: false },
): DashboardAlert[] {
  const alerts: DashboardAlert[] = [];
  const myTeam = gameState.teams.find((team) => team.id === gameState.manager.team_id);
  const urgentUnreadCount = gameState.messages.filter((message) => {
    return (
      !message.read &&
      message.priority === "Urgent" &&
      isMessageVisible(message.date, gameState.clock?.current_date)
    );
  }).length;

  // When the staff raise their urgent warning is the backend's rule, the one their inbox message
  // follows; the text says how many players are in a critical state.
  if (fitness?.warning === "Critical") {
    alerts.push({
      id: "exhausted",
      text: t("dashboard.alerts.exhausted", { count: fitness.critical_count }),
      tab: "Training",
      severity: "warn",
    });
  }

  alerts.push(...elevenAlerts(blockers, hasMatchToday, t));

  if (urgentUnreadCount > 0) {
    alerts.push({
      id: "urgent",
      text: t("dashboard.alerts.urgentUnread", { count: urgentUnreadCount }),
      tab: "Inbox",
      severity: "warn",
    });
  }

  if (myTeam && financeSnapshot) {
    if (financeSnapshot.currentlyInDebt || financeSnapshot.runwayStatus === "critical") {
      alerts.push({
        id: "finance_crisis",
        text: t("dashboard.alerts.financeCrisis", {
          balance: formatVal(myTeam.finance),
          weeks: financeSnapshot.cashRunwayWeeks ?? 0,
        }),
        tab: "Finances",
        severity: "warn",
      });
    } else if (financeSnapshot.runwayStatus === "warning") {
      alerts.push({
        id: "finance_runway",
        text: t("dashboard.alerts.financeRunway", {
          count: financeSnapshot.cashRunwayWeeks,
        }),
        tab: "Finances",
        severity: "warn",
      });
    }

    if (
      financeSnapshot.wageBudgetStatus === "warning" ||
      financeSnapshot.wageBudgetStatus === "critical"
    ) {
      alerts.push({
        id: "wage_pressure",
        text: t("dashboard.alerts.wagePressure", {
          percent: financeSnapshot.wageBudgetUsagePercent,
        }),
        tab: "Finances",
        severity: "warn",
      });
    }
  }

  return alerts;
}

export function todayMatch(gameState: GameStateData | null, t: TFunction) {
  const todayMatchFixture = gameState ? getTodayMatchFixture(gameState) : null;
  const todayMatchCompetitionName =
    gameState && todayMatchFixture
      ? getFixtureCompetitionName(gameState, todayMatchFixture, t)
      : undefined;
  const hasMatchToday = todayMatchFixture !== null;
  return { todayMatchFixture, todayMatchCompetitionName, hasMatchToday };
}

export function dashboardPageAlerts(
  home: Pick<
    DashboardTabContentModel,
    "gameState" | "seasonComplete" | "seasonTransition" | "managerStanding" | "boardExpectation"
  >,
  hasMatchToday: boolean,
  t: DashboardAlertTranslator,
  financeVerdict: DashboardFinanceVerdict | null,
  squadFitness: SquadFitness | null,
  blockers: ClubAnswer<TimeBlocker[]>,
): DashboardAlert[] {
  const { gameState, seasonComplete, seasonTransition, managerStanding, boardExpectation } = home;
  // The board's warning leads: it is the one that can cost the manager the job.
  const homeShowsBoardCard =
    gameState.manager.team_id !== null &&
    !seasonComplete &&
    seasonTransition === null &&
    hasBoardCard(boardExpectation, gameState.board_objectives ?? []);
  const boardAlert = boardWarningAlert(managerStanding, homeShowsBoardCard, t);
  return [
    ...(boardAlert ? [boardAlert] : []),
    ...getDashboardAlerts(gameState, hasMatchToday, t, financeVerdict, squadFitness, blockers),
  ];
}
