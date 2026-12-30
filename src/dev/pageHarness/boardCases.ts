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

const BASIS: BoardExpectationView["basis"] = {
  ovr_rank: 6,
  clubs: 20,
  squad_points: 54.5,
  last_season_points: 1.5,
  ambition: [
    { factor: "honours", points: 2 },
    { factor: "resources", points: -1.5 },
    { factor: "staff", points: 1 },
  ],
  season_limit_points: 0,
};

/** The takeover contract's own basis, over its 18 matches: its parts add up to the 24 asked. */
const TAKEOVER_BASIS: BoardExpectationView["basis"] = {
  ovr_rank: 6,
  clubs: 20,
  squad_points: 22.4,
  last_season_points: 0.7,
  ambition: [
    { factor: "honours", points: 0.8 },
    { factor: "resources", points: -0.2 },
    { factor: "staff", points: 0.3 },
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

/** 5th or 52 points over 38 matches, half played: the shape of a whole-edition mandate. */
const MIDSEASON: BoardExpectationView = {
  ...LEAGUE,
  in_play: true,
  scope: "full_edition",
  position_target: 5,
  points_floor: 52,
  requested_points: 57.5,
  games: 38,
  expected_wins: 15,
  progress: { place: 4, clubs: 20, points: 34, played: 19, remaining: 19 },
  pace: { judged: 19, earned: 34, expected: 30.2, line: 27.7, on_course: true },
  basis: BASIS,
  pressure: NO_PRESSURE,
};

interface BoardCase {
  expectation: BoardExpectationView | null;
  standing: ManagerStanding;
  /** The season's objective rows as the mandate sets them; the generated career's when absent. */
  objectives?: BoardObjective[];
  /** The board's satisfaction, where the generated career's would contradict the warning. */
  satisfaction?: number;
  /** The club's balance below zero, its wage bill still within its budget. */
  inDebt?: boolean;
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

const WAGE_BUDGET_ROW = (kept: boolean) => row("FinancialStability", 100, kept);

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
          warning: "none",
          // Mid-season nothing is met yet: the board judges the target when the league is done.
          demands: { met: 0, total: 1, wage_budget_kept: true },
        },
        objectives: [
          row("LeaguePosition", 5, false),
          row("LeaguePoints", 52, false),
          row("Wins", 15, false),
          WAGE_BUDGET_ROW(true),
        ],
      };
    case "offCourse":
      return {
        expectation: {
          ...MIDSEASON,
          progress: { place: 11, clubs: 20, points: 22, played: 19, remaining: 19 },
          pace: { judged: 19, earned: 22, expected: 28.6, line: 26.1, on_course: false },
          pressure: { results: -14, finance: -9, review: 0, drift: 0, cause: "both" },
        },
        standing: {
          ...managerStanding,
          board: "under_threat",
          warning: "warned",
          warning_cause: "both",
          demands: { met: 0, total: 1, wage_budget_kept: false },
        },
        satisfaction: 24,
        objectives: [
          row("LeaguePosition", 5, false),
          row("LeaguePoints", 52, false),
          row("Wins", 15, false),
          WAGE_BUDGET_ROW(false),
        ],
      };
    case "takeover":
      return {
        expectation: {
          ...MIDSEASON,
          scope: "matches_left",
          position_target: null,
          points_floor: 21,
          requested_points: 24,
          games: 18,
          expected_wins: 6,
          basis: TAKEOVER_BASIS,
          progress: { place: 17, clubs: 20, points: 8, played: 6, remaining: 12 },
          pace: { judged: 6, earned: 8, expected: 7.9, line: 6.4, on_course: true },
        },
        standing: {
          ...managerStanding,
          warning: "none",
          demands: { met: 0, total: 1, wage_budget_kept: true },
        },
        objectives: [row("LeaguePoints", 21, false), row("Wins", 6, false), WAGE_BUDGET_ROW(true)],
      };
    case "finalWarning":
      // On course on the pitch, on a final warning over the club's finances alone.
      return {
        expectation: {
          ...MIDSEASON,
          pressure: { results: 2, finance: -34, review: 0, drift: 0, cause: "finances" },
        },
        standing: {
          ...managerStanding,
          board: "under_threat",
          warning: "final_warning",
          warning_cause: "finances",
          demands: { met: 0, total: 1, wage_budget_kept: false },
        },
        satisfaction: 17,
        objectives: [
          row("LeaguePosition", 5, false),
          row("LeaguePoints", 52, false),
          row("Wins", 15, false),
          WAGE_BUDGET_ROW(false),
        ],
      };
    case "unjudged":
      // The edition under way, the club's first match still to come: no verdict yet.
      return {
        ...boardCase("onCourse"),
        expectation: {
          ...MIDSEASON,
          progress: { place: 7, clubs: 20, points: 0, played: 0, remaining: 38 },
          pace: { judged: 0, earned: 0, expected: 0, line: 0, on_course: true },
        },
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
      // wages alone, and the debt is the dashboard's finance alert's to tell.
      return { ...boardCase("onCourse"), inDebt: true };
  }
}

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
        answer.inDebt ? { ...game, teams: teamsWithUserBalance(DEBT_BALANCE) } : game,
    }),
    ...(answer.inDebt && {
      get_finance_snapshot: () => ({
        snapshot: {
          ...financeSnapshot,
          currently_in_debt: true,
          currently_over_budget: false,
          runway_status: "critical",
          overall_status: "critical",
        },
        previews: financePreviews,
      }),
    }),
  };
}
