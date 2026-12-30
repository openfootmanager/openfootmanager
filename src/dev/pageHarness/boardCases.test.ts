import { describe, expect, it } from "vitest";

import { boardCase, boardHandlers } from "./boardCases";
import { boardExpectation, managerStanding } from "./fixture.generated";
import { HARNESS_BOARDS } from "./harnessPage";

/** The states set from a mandate, in season: all but the generated career's and the older save. */
const MANDATE_SEASON = HARNESS_BOARDS.filter(
  (state) => state !== "fixture" && state !== "olderSave",
);

describe("boardCases", () => {
  /**
   * Given the generated career's own board state
   * When the harness answers Home
   * Then it gives the generated expectation and standing, untouched
   */
  it("answers the generated career's board as it is", () => {
    const handlers = boardHandlers("fixture");

    expect(handlers.get_board_expectation({})).toBe(boardExpectation);
    expect(handlers.get_manager_standing({})).toBe(managerStanding);
  });

  /**
   * Given the off-course state
   * When the harness answers Home and the dashboard
   * Then the guard reads off course and the board has warned, blaming both causes, so the card
   *      and the alert both show
   */
  it("warns an off-course manager over both causes", () => {
    const { expectation, standing } = boardCase("offCourse");

    expect(expectation?.pace.on_course).toBe(false);
    expect(standing.warning).toBe("warned");
    expect(standing.warning_cause).toBe("both");
  });

  /**
   * Given the final-warning state
   * When the harness answers Home and the dashboard
   * Then the guard reads on course while the board gives its final warning over the finances
   *      alone, and its satisfaction is one that earns a final warning
   */
  it("gives an on-course manager a final warning over the finances", () => {
    const { expectation, standing } = boardCase("finalWarning");
    const answerGame = boardHandlers("finalWarning").get_active_game;
    if (!answerGame) throw new Error("the finalWarning state answers no game");
    const game = answerGame({}) as { manager: { satisfaction: number } };

    expect(expectation?.pace.on_course).toBe(true);
    expect(standing.warning).toBe("final_warning");
    expect(standing.warning_cause).toBe("finances");
    expect(game.manager.satisfaction).toBe(17);
  });

  /**
   * Given the off-course and on-course states
   * When the harness answers Home
   * Then each counts the season target alone, with the wage budget apart: overspent while the
   *      board blames finances too, kept when on course
   */
  it("shows the wage budget apart in the in-season states", () => {
    expect(boardCase("offCourse").standing.demands).toEqual({
      met: 0,
      total: 1,
      wage_budget_kept: false,
    });
    expect(boardCase("onCourse").standing.demands.wage_budget_kept).toBe(true);
  });

  /**
   * Given each in-season state
   * When the harness answers the game
   * Then its objective rows are the mandate's, not the generated career's: the takeover's points
   *      only, and the edition's place and points; the generated career's state keeps its own
   */
  it("answers in-season objective rows that match the board's target", () => {
    const rowsOf = (board: Parameters<typeof boardHandlers>[0]) => {
      const answerGame = boardHandlers(board).get_active_game;
      if (!answerGame) throw new Error(`the ${board} state answers no game`);
      const game = answerGame({}) as { board_objectives: { objective_type: string }[] };
      return game.board_objectives.map((objective) => objective.objective_type);
    };

    expect(rowsOf("offCourse")).toEqual([
      "LeaguePosition",
      "LeaguePoints",
      "Wins",
      "FinancialStability",
    ]);
    expect(rowsOf("takeover")).toEqual(["LeaguePoints", "Wins", "FinancialStability"]);
    expect(boardHandlers("fixture").get_active_game).toBeUndefined();
  });

  /**
   * Given an in-season state
   * When the harness answers the game
   * Then each row's description is the key the backend sends, the wins row its milestone's, so
   *      Home words them as it would in a real career
   */
  it("words the objective rows with the backend's keys", () => {
    const answerGame = boardHandlers("onCourse").get_active_game;
    if (!answerGame) throw new Error("the onCourse state answers no game");
    const game = answerGame({}) as { board_objectives: { description: string }[] };

    expect(game.board_objectives.map((objective) => objective.description)).toEqual([
      "boardObjectives.objective.LeaguePosition",
      "boardObjectives.objective.LeaguePoints",
      "boardObjectives.objective.WinsMilestone",
      "boardObjectives.objective.FinancialStability",
    ]);
  });

  /**
   * Given the in-debt state
   * When the harness answers the game and its finances
   * Then the club is in debt with its wage bill within budget, and the board reads the wage
   *      budget kept and sends no warning
   */
  it("answers a club in debt within its wage budget, not warned", () => {
    const handlers = boardHandlers("inDebt");
    const finances = handlers.get_finance_snapshot?.({}) as {
      snapshot: { currently_in_debt: boolean; currently_over_budget: boolean };
    };

    expect(finances.snapshot.currently_in_debt).toBe(true);
    expect(finances.snapshot.currently_over_budget).toBe(false);
    expect(boardCase("inDebt").standing.demands.wage_budget_kept).toBe(true);
    expect(boardCase("inDebt").standing.warning).toBe("none");
  });

  /**
   * Given the takeover state
   * When the harness answers Home
   * Then it is a contract for the matches left, in points only
   */
  it("gives a takeover contract in points only", () => {
    const { expectation } = boardCase("takeover");

    expect(expectation?.scope).toBe("matches_left");
    expect(expectation?.position_target).toBeNull();
  });

  /**
   * Given every in-season state
   * When the harness answers Home
   * Then the reasons the card lists add up to the points the board asks, as the backend's do
   */
  it("gives every in-season state reasons that add up to the points asked", () => {
    for (const board of MANDATE_SEASON) {
      const { expectation } = boardCase(board);
      const basis = expectation?.basis;
      if (!expectation || !basis) throw new Error(`the ${board} state has no reasons`);
      const ambition = basis.ambition.reduce((sum, part) => sum + part.points, 0);
      const parts =
        basis.squad_points + basis.last_season_points + ambition + basis.season_limit_points;

      expect(parts, board).toBeCloseTo(expectation.requested_points, 9);
    }
  });

  /**
   * Given every in-season state
   * When the harness answers Home
   * Then no factor of the board's ambition asks for more than its weight allows, in points a
   *      match, over the matches the target covers
   */
  it("keeps every factor of the ambition within what the board can ask", () => {
    const mostAMatch: Record<string, number> = { honours: 0.02, resources: 0.03, staff: 0.01 };
    for (const board of MANDATE_SEASON) {
      const { expectation } = boardCase(board);
      if (!expectation?.basis) throw new Error(`the ${board} state has no reasons`);
      for (const { factor, points } of expectation.basis.ambition) {
        const most = (mostAMatch[factor] ?? 0) * expectation.games;
        expect(Math.abs(points), `${board}, ${factor}`).toBeLessThanOrEqual(most);
      }
    }
  });

  /**
   * Given every in-season state, the club in debt whose wages are within budget among them
   * When the harness answers the game
   * Then the saved rows are the current target's and none is met: the board marks them once the league is complete, whatever the wage
   *      budget reads today
   */
  it("meets no saved row before the season is over", () => {
    for (const board of MANDATE_SEASON) {
      const rows = boardCase(board).objectives ?? [];
      expect(boardCase(board).standing.objectives, board).toBe("current_target");
      expect(rows.length, board).toBeGreaterThan(0);
      expect(
        rows.filter((row) => row.met),
        board,
      ).toEqual([]);
    }
    expect(boardCase("inDebt").standing.demands.wage_budget_kept).toBe(true);
  });

  /**
   * Given every in-season state
   * When the harness answers Home
   * Then the floor and the line are the backend's for what is asked: 57.5 points over 38 matches
   *      allow a margin of 4.5, 24 over 18 one of 3, and the line is the points expected less
   *      the part of the margin already played, with the points that reach it and the verdict
   *      that follows from them
   */
  it("gives every in-season state a target and a line the board could set", () => {
    for (const board of MANDATE_SEASON) {
      const { expectation } = boardCase(board);
      if (!expectation) throw new Error(`the ${board} state has no target`);
      const { requested_points, points_floor, games, pace } = expectation;
      const margin = requested_points - points_floor;

      expect(margin, board).toBe(games === 38 ? 4.5 : 3);
      expect(pace.line, board).toBeCloseTo(pace.expected - (margin * pace.judged) / games, 9);
      expect(pace.on_course_from, board).toBe(Math.ceil(pace.line));
      expect(pace.on_course, board).toBe(pace.earned >= pace.on_course_from);
    }
  });

  /**
   * Given each state with a fall on the board's record
   * When the harness answers Home and the standing
   * Then the satisfaction is what the fall leaves of the board's 50, or of the 51 it was still
   *      satisfied at, the warning is the one it earns, and the mood and the cause agree with it
   */
  it("gives every fall the satisfaction, the warning and the cause it earns", () => {
    const fallen = [
      { board: "offCourse", from: 50, warning: "warned", mood: "under_threat" },
      { board: "finalWarning", from: 50, warning: "final_warning", mood: "under_threat" },
      { board: "inDebt", from: 51, warning: "none", mood: "concerned" },
    ] as const;
    for (const { board, from, warning, mood } of fallen) {
      const { expectation, standing, satisfaction } = boardCase(board);
      if (!expectation) throw new Error(`the ${board} state has no target`);
      const { results, finance, review, drift, cause } = expectation.pressure;

      expect(satisfaction, board).toBe(from + results + finance + review + drift);
      expect(standing, board).toMatchObject({ warning, warning_cause: cause, board: mood });
    }
  });

  /**
   * Given a takeover of a club that had 17 points and 4 wins
   * When the harness answers the game
   * Then the saved rows are the season's totals, 38 points and 10 wins, as the backend writes
   *      them, while the contract asks for 21 points and hopes for 6 wins
   */
  it("counts what the club had before a takeover in its saved rows alone", () => {
    const { expectation, objectives } = boardCase("takeover");
    const target = (type: string) => objectives?.find((row) => row.objective_type === type)?.target;

    expect([target("LeaguePoints"), target("Wins")]).toEqual([38, 10]);
    expect([expectation?.points_floor, expectation?.expected_wins]).toEqual([21, 6]);
  });

  /**
   * Given every in-season state but the one before the first judged match
   * When the harness answers Home
   * Then each is in play with matches judged: the card gives a verdict in each
   */
  it("plays every in-season state", () => {
    for (const board of MANDATE_SEASON.filter((state) => state !== "unjudged")) {
      const { expectation } = boardCase(board);
      expect(expectation?.in_play, board).toBe(true);
      expect(expectation?.pace.judged, board).toBeGreaterThan(0);
    }
  });

  /**
   * Given the state before the first judged match
   * When the harness answers Home
   * Then the edition is in play with nothing judged, so the card gives no verdict yet
   */
  it("answers an edition under way with nothing judged", () => {
    const { expectation } = boardCase("unjudged");

    expect(expectation?.in_play).toBe(true);
    expect(expectation?.pace.judged).toBe(0);
    expect(expectation?.progress.played).toBe(0);
  });

  /**
   * Given an older save's state
   * When the harness answers Home and the game
   * Then there is no board view, the four objectives are counted together with the wage budget
   *      among them, the wins row keeps its older wording, a demand and not a milestone, and the
   *      board has warned over results
   */
  it("answers an older save's objectives without a mandate", () => {
    const { expectation, standing } = boardCase("olderSave");
    const answerGame = boardHandlers("olderSave").get_active_game;
    if (!answerGame) throw new Error("the olderSave state answers no game");
    const game = answerGame({}) as { board_objectives: { description: string }[] };

    expect(expectation).toBeNull();
    expect(standing.demands).toEqual({ met: 1, total: 4, wage_budget_kept: null });
    expect(standing.objectives).toBe("demands");
    expect(standing).toMatchObject({ warning: "warned", warning_cause: "results" });
    expect(game.board_objectives.map((objective) => objective.description)).toContain(
      "boardObjectives.objective.Wins",
    );
  });
});
