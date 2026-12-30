import type { BackendFinanceSnapshotResponseData } from "../../services/financeService";
import type { BoardObjective } from "../../store/gameStore";
import type { BoardExpectationView } from "../../store/generated/BoardExpectationView";
import type { ManagerStanding } from "../../store/generated/ManagerStanding";
import {
  boardExpectation,
  financePreviews,
  financeSnapshot,
  gameState,
  managerStanding,
} from "./fixture.generated";
import type { CommandHandlers } from "./harnessIpc";
import type { HarnessBoard } from "./harnessPage";

/** The league the cases are played in: the generated career's, so the card names a real one. */
const LEAGUE = {
  competition_id: boardExpectation?.competition_id ?? "league",
  competition_name: boardExpectation?.competition_name ?? "League",
  season: boardExpectation?.season ?? 2026,
};

/** The edition's basis, over its 38 matches: its parts add up to the 57.5 asked. */
const BASIS: BoardExpectationView["basis"] = {
  ovr_rank: 6,
  clubs: 20,
  squad_points: 55.84,
  last_season_points: 1.5,
  ambition: [
    { factor: "honours", points: 0.52 },
    { factor: "resources", points: -0.66 },
    { factor: "staff", points: 0.3 },
  ],
  season_limit_points: 0,
};

/** The takeover contract's own basis, over its 18 matches: its parts add up to the 24 asked. */
const TAKEOVER_BASIS: BoardExpectationView["basis"] = {
  ovr_rank: 6,
  clubs: 20,
  squad_points: 23.22,
  last_season_points: 0.7,
  ambition: [
    { factor: "honours", points: 0.25 },
    { factor: "resources", points: -0.31 },
    { factor: "staff", points: 0.14 },
  ],
  season_limit_points: 0,
};

const NO_PRESSURE: BoardExpectationView["pressure"] = {
  results: 0,
  finance: 0,
  review: 0,
  drift: 0,
  cause: "results",
};

/**
 * 5th or 53 points over 38 matches, half played: the shape of a whole-edition mandate. The floor and
 * the line are what the backend works out from the 57.5 asked and the points expected so far.
 */
const MIDSEASON: BoardExpectationView = {
  ...LEAGUE,
  in_play: true,
  scope: "full_edition",
  position_target: 5,
  points_floor: 53,
  requested_points: 57.5,
  games: 38,
  expected_wins: 15,
  progress: { place: 4, clubs: 20, points: 34, won: 10, played: 19, remaining: 19 },
  pace: {
    judged: 19,
    earned: 34,
    expected: 30.2,
    line: 27.95,
    on_course_from: 28,
    on_course: true,
  },
  basis: BASIS,
  pressure: NO_PRESSURE,
};

interface BoardCase {
  expectation: BoardExpectationView | null;
  standing: ManagerStanding;
  /** The season's objective rows as the mandate sets them; the generated career's when absent. */
  objectives?: BoardObjective[];
  /** The board's satisfaction after the matches and charges so far; the career's when absent. */
  satisfaction?: number;
  /** What the club's finances are in, where it is not the generated career's health. */
  finances?: "inDebt" | "overWageBudget";
}

/** The balance of a club in debt: what the dashboard's finance alert names. */
const DEBT_BALANCE = -1_250_000;

/**
 * One objective row as a mandate sets it: its description is the translation key the backend
 * sends, and a mandate's wins are its milestone. An older save's rows are worded by their type.
 */
function row(
  objective_type: BoardObjective["objective_type"],
  target: number,
  met: boolean,
  setBy: "mandate" | "olderSave" = "mandate",
): BoardObjective {
  const wording =
    objective_type === "Wins" && setBy === "mandate" ? "WinsMilestone" : objective_type;
  const description = `boardObjectives.objective.${wording}`;
  return { id: `obj_${objective_type}`, description, target, objective_type, met };
}

/**
 * The rows a mandate sets: its target, met by its place or its points, its wins and the wage
 * budget. None is met before the league is complete. Their numbers are the season's, so a
 * takeover's add what the club had `banked` before it.
 */
function mandateRows(
  { position_target, points_floor, expected_wins }: BoardExpectationView,
  banked = { points: 0, wins: 0 },
): BoardObjective[] {
  return [
    ...(position_target === null ? [] : [row("LeaguePosition", position_target, false)]),
    row("LeaguePoints", banked.points + points_floor, false),
    row("Wins", banked.wins + expected_wins, false),
    row("FinancialStability", 100, false),
  ];
}

/**
 * The board's answers in each state: the numbers the backend would send at that point of a
 * season, so Home's card can be seen mid-season, warned and after a takeover. The fixture career
 * is a fresh one, before its first match, so only its own state comes from the generator.
 */
export function boardCase(board: HarnessBoard): BoardCase {
  switch (board) {
    case "fixture":
      return { expectation: boardExpectation, standing: managerStanding };
    case "onCourse":
      return {
        expectation: MIDSEASON,
        standing: {
          ...managerStanding,
          board: "satisfied",
          warning: "none",
          // Mid-season nothing is met yet: the board judges the target when the league is done.
          demands: { met: 0, total: 1, wage_budget_kept: true },
          objectives: "current_target",
        },
        satisfaction: 55,
        objectives: mandateRows(MIDSEASON),
      };
    case "offCourse":
      // From 50: 10.6 points behind what was expected cost 13, and seven weeks over the wage
      // budget, once a new manager's first 13 are past, 14.
      return {
        expectation: {
          ...MIDSEASON,
          progress: { place: 16, clubs: 20, points: 18, won: 5, played: 19, remaining: 19 },
          pace: {
            judged: 19,
            earned: 18,
            expected: 28.6,
            line: 26.35,
            on_course_from: 27,
            on_course: false,
          },
          pressure: { results: -13, finance: -14, review: 0, drift: 0, cause: "both" },
        },
        standing: {
          ...managerStanding,
          board: "under_threat",
          warning: "warned",
          warning_cause: "both",
          demands: { met: 0, total: 1, wage_budget_kept: false },
          objectives: "current_target",
        },
        satisfaction: 23,
        finances: "overWageBudget",
        objectives: mandateRows(MIDSEASON),
      };
    case "takeover": {
      const contract: BoardExpectationView = {
        ...MIDSEASON,
        scope: "matches_left",
        position_target: null,
        points_floor: 21,
        requested_points: 24,
        games: 18,
        expected_wins: 6,
        basis: TAKEOVER_BASIS,
        progress: { place: 17, clubs: 20, points: 8, won: 2, played: 6, remaining: 12 },
        pace: {
          judged: 6,
          earned: 8,
          expected: 7.9,
          line: 6.9,
          on_course_from: 7,
          on_course: true,
        },
      };
      return {
        expectation: contract,
        standing: {
          ...managerStanding,
          board: "satisfied",
          warning: "none",
          demands: { met: 0, total: 1, wage_budget_kept: true },
          objectives: "current_target",
        },
        satisfaction: 50,
        objectives: mandateRows(contract, { points: 17, wins: 4 }),
      };
    }
    case "finalWarning":
      // On course on the pitch, on a final warning over the club's finances. A second season: the
      // finances cost 15, the most a season allows, in each; last season's results 12 and its
      // review 6; the summer gave 10 back; and this season's results have earned 5.
      return {
        expectation: {
          ...MIDSEASON,
          pressure: { results: -7, finance: -30, review: -6, drift: 10, cause: "finances" },
        },
        standing: {
          ...managerStanding,
          board: "under_threat",
          warning: "final_warning",
          warning_cause: "finances",
          demands: { met: 0, total: 1, wage_budget_kept: false },
          objectives: "current_target",
        },
        satisfaction: 17,
        finances: "overWageBudget",
        objectives: mandateRows(MIDSEASON),
      };
    case "unjudged":
      // The edition under way, the club's first match still to come: no verdict yet.
      return {
        ...boardCase("onCourse"),
        expectation: {
          ...MIDSEASON,
          progress: { place: 7, clubs: 20, points: 0, won: 0, played: 0, remaining: 38 },
          pace: { judged: 0, earned: 0, expected: 0, line: 0, on_course_from: 0, on_course: true },
        },
        satisfaction: 50,
      };
    case "olderSave":
      // Objectives set before the mandates: no board view, four demands counted together, the
      // wage budget among them. Warned, so the card names the cause with no target to show.
      return {
        expectation: null,
        standing: {
          ...managerStanding,
          board: "under_threat",
          warning: "warned",
          warning_cause: "results",
          demands: { met: 1, total: 4, wage_budget_kept: null },
          objectives: "demands",
        },
        satisfaction: 22,
        objectives: [
          row("LeaguePosition", 8, false, "olderSave"),
          row("Wins", 14, true, "olderSave"),
          row("GoalsScored", 50, false, "olderSave"),
          row("FinancialStability", 100, false, "olderSave"),
        ],
      };
    case "inDebt":
      // On course and not warned, in debt but within the wage budget: the board's card reads the
      // wages alone, and the debt is the dashboard's finance alert's to tell. The finances have
      // cost the season's 15, from 55: 4 while the board was still satisfied, 11 since.
      return {
        ...boardCase("onCourse"),
        expectation: {
          ...MIDSEASON,
          pressure: { results: 0, finance: -11, review: 0, drift: 0, cause: "finances" },
        },
        standing: {
          ...boardCase("onCourse").standing,
          board: "concerned",
          warning_cause: "finances",
        },
        satisfaction: 40,
        finances: "inDebt",
      };
  }
}

/** The wage budget used, in percent, by a club that overspends it. */
const OVERSPENT_PERCENT = 104;

/** The finance snapshot's part of each trouble a club can be in. */
const FINANCE_TROUBLE: Record<
  NonNullable<BoardCase["finances"]>,
  Partial<BackendFinanceSnapshotResponseData["snapshot"]>
> = {
  inDebt: {
    currently_in_debt: true,
    currently_over_budget: false,
    runway_status: "critical",
    overall_status: "critical",
  },
  overWageBudget: {
    currently_over_budget: true,
    wage_budget_usage_percent: OVERSPENT_PERCENT,
    weekly_wage_spend: Math.round((financeSnapshot.weekly_wage_budget * OVERSPENT_PERCENT) / 100),
    wage_budget_status: "warning",
    overall_status: "warning",
  },
};

/** The generated career's clubs with the user's club's balance at `balance`. */
function teamsWithUserBalance(balance: number): typeof gameState.teams {
  return gameState.teams.map((team) =>
    team.id === gameState.manager.team_id ? { ...team, finance: balance } : team,
  );
}

/**
 * The commands the board's state answers: Home's card, the dashboard's alert and, in season, the
 * objective rows the mandate set, so the card's rows match its target.
 */
export function boardHandlers(board: HarnessBoard): CommandHandlers {
  const answer = boardCase(board);
  const objectives = answer.objectives;
  const trouble = answer.finances && FINANCE_TROUBLE[answer.finances];
  const manager = {
    ...gameState.manager,
    satisfaction: answer.satisfaction ?? gameState.manager.satisfaction,
  };
  const game = objectives && { ...gameState, manager, board_objectives: objectives };
  return {
    get_board_expectation: () => answer.expectation,
    get_manager_standing: () => answer.standing,
    ...(game && {
      get_active_game: () =>
        answer.finances === "inDebt"
          ? { ...game, teams: teamsWithUserBalance(DEBT_BALANCE) }
          : game,
    }),
    ...(answer.finances && {
      get_finance_snapshot: () => ({
        snapshot: { ...financeSnapshot, ...trouble },
        previews: financePreviews,
      }),
    }),
  };
}
