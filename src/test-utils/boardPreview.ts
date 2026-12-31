import type { BoardExpectationView } from "../store/generated/BoardExpectationView";
import type { BoardPreview } from "../store/generated/BoardPreview";

/**
 * What the backend answers of a club whose season has not begun: 5th or 52 points from 38 matches,
 * the wages within their budget and 15 wins hoped for.
 */
export function boardPreview(
  expectation: Partial<BoardExpectationView> = {},
  wage_budget_percent: number | null = 100,
): BoardPreview {
  return {
    expectation: {
      competition_id: "l1",
      competition_name: "Premier Division",
      season: 2026,
      in_play: false,
      scope: "full_edition",
      position_target: 5,
      points_floor: 52,
      requested_points: 57.5,
      games: 38,
      expected_wins: 15,
      progress: { place: null, clubs: 20, points: 0, won: 0, played: 0, remaining: 38 },
      pace: { judged: 0, earned: 0, expected: 0, line: 0, on_course_from: 0, on_course: true },
      basis: {
        ovr_rank: 6,
        clubs: 20,
        squad_points: 57.5,
        last_season_points: 0,
        ambition: [],
        season_limit_points: 0,
      },
      pressure: { results: 0, finance: 0, review: 0, drift: 0, cause: "results" },
      ...expectation,
    },
    wage_budget_percent,
  };
}

/** The same club taken over with 18 matches left: 21 points from them, and no place. */
export function midSeasonBoardPreview(): BoardPreview {
  return boardPreview({
    in_play: true,
    scope: "matches_left",
    position_target: null,
    points_floor: 21,
    requested_points: 24,
    games: 18,
    expected_wins: 6,
    basis: null,
  });
}
