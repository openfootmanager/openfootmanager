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
import { foldForSearch } from "../../lib/searchText";
import type { TimeBlocker } from "../../store/generated/TimeBlocker";
import type { UnreadMail } from "../../store/generated/UnreadMail";
import { getBlockerText } from "../../utils/blockerUtils";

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

/** What the backend has answered of the club and its manager, each null until it has. */
export interface DashboardAnswers {
  finances: DashboardFinanceVerdict | null;
  fitness: SquadFitness | null;
  blockers: ClubAnswer<TimeBlocker[]>;
  unreadMail: UnreadMail | null;
}

export function getTodayMatchFixture(gameState: GameStateData): FixtureData | null {
  const today = gameState.clock.current_date.split("T")[0];

  return (
    getClubFixtures(gameState).find(
      (fixture) => fixture.date === today && fixture.status === "Scheduled",
    ) ?? null
  );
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
  const trimmedQuery = query.trim();
  const normalizedQuery = foldForSearch(trimmedQuery);

  if (trimmedQuery.length < 2) {
    return {
      matchedPlayers: [],
      matchedTeams: [],
    };
  }

  return {
    matchedPlayers: gameState.players
      .filter((player) => {
        return (
          foldForSearch(player.full_name).includes(normalizedQuery) ||
          foldForSearch(player.match_name).includes(normalizedQuery)
        );
      })
      .slice(0, 5),
    matchedTeams: gameState.teams
      .filter((team) => {
        return (
          foldForSearch(team.name).includes(normalizedQuery) ||
          foldForSearch(team.short_name).includes(normalizedQuery)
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
  { finances, fitness, blockers, unreadMail }: Partial<DashboardAnswers>,
): DashboardAlert[] {
  const alerts: DashboardAlert[] = [];
  const myTeam = gameState.teams.find((team) => team.id === gameState.manager.team_id);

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

  if (blockers) {
    alerts.push(...elevenAlerts(blockers, hasMatchToday, t));
  }

  if (unreadMail && unreadMail.urgent > 0) {
    alerts.push({
      id: "urgent",
      text: t("dashboard.alerts.urgentUnread", { count: unreadMail.urgent }),
      tab: "Inbox",
      severity: "warn",
    });
  }

  if (myTeam && finances) {
    if (finances.currentlyInDebt || finances.runwayStatus === "critical") {
      alerts.push({
        id: "finance_crisis",
        text: t("dashboard.alerts.financeCrisis", {
          balance: formatVal(myTeam.finance),
          weeks: finances.cashRunwayWeeks ?? 0,
        }),
        tab: "Finances",
        severity: "warn",
      });
    } else if (finances.runwayStatus === "warning") {
      alerts.push({
        id: "finance_runway",
        text: t("dashboard.alerts.financeRunway", {
          count: finances.cashRunwayWeeks,
        }),
        tab: "Finances",
        severity: "warn",
      });
    }

    if (finances.wageBudgetStatus === "warning" || finances.wageBudgetStatus === "critical") {
      alerts.push({
        id: "wage_pressure",
        text: t("dashboard.alerts.wagePressure", {
          percent: finances.wageBudgetUsagePercent,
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
  answers: DashboardAnswers,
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
    ...getDashboardAlerts(gameState, hasMatchToday, t, answers),
  ];
}
